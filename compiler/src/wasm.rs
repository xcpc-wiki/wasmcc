mod calls;
mod encoding;
mod expressions;
mod heap;
mod instructions;
mod statements;
mod variadic;

use crate::{
    Result, Span, error,
    parser::{
        ArrayBound, ArrayLayout, CompiledUnit, Decl, Expr, ExprKind, FileInitializer, FileValue,
        Function, Parameter, Scalar, Stmt, StmtKind,
    },
};
use encoding::{constant, name_bytes, op_index, section, sleb, uleb};
use heap::{allocation_body, deallocation_body, try_allocation_body};
use std::collections::HashMap;

const FUNCTION_TYPE_BASE: u32 = 3;
const STATIC_BASE: u8 = 5;
pub(crate) const STDIO_BYTES: i32 = 8 * 4;
pub(crate) const MEMORY_BYTES: i32 = 1024 * 1024 * 1024;
pub(crate) const FRAME_BYTES_MAX: i32 = i32::MAX & !15;
// Free-list heads are stored between static data and heap payloads.
const HEAP_BUCKET_BYTES: i32 = 128;
pub(crate) const STATIC_BYTES_MAX: i32 = MEMORY_BYTES - HEAP_BUCKET_BYTES;
struct Signature<'a> {
    index: u32,
    params: &'a [Parameter],
    is_void: bool,
    scalar: Scalar,
    variadic: bool,
}

struct IndirectSignature {
    params: Vec<Scalar>,
    result: Option<Scalar>,
}
#[derive(Clone)]
struct Variable {
    offset: i32,
    array: bool,
    scalar: Scalar,
}
#[derive(PartialEq)]
enum Value {
    Int,
    Text,
    Pointer,
    Void,
    Numeric(Scalar),
}
struct Data {
    start: i32,
    bytes: Vec<u8>,
}
impl Data {
    fn string(&mut self, s: &str) -> Result<i32> {
        let address = self.start + self.bytes.len() as i32;
        if s.len() >= (STATIC_BYTES_MAX - address) as usize {
            return error(Span { line: 1, column: 1 }, core_message!(LinearMemoryLimit));
        }
        self.bytes.extend_from_slice(s.as_bytes());
        self.bytes.push(0);
        Ok(address)
    }
}

pub(crate) fn compile_c(unit: CompiledUnit, emit: bool) -> Result<Vec<u8>> {
    compile_impl(unit.functions, unit.static_end, unit.initializers, None, emit)
}

pub(crate) fn compile_with_statics(
    functions: Vec<Function>,
    strings_start: i32,
    exit_cleanup: &str,
    emit: bool,
) -> Result<Vec<u8>> {
    compile_impl(functions, strings_start, Vec::new(), Some(exit_cleanup), emit)
}

fn compile_impl(
    functions: Vec<Function>,
    strings_start: i32,
    mut initializers: Vec<FileInitializer>,
    exit_cleanup: Option<&str>,
    emit: bool,
) -> Result<Vec<u8>> {
    if strings_start > STATIC_BYTES_MAX {
        return error(Span { line: 1, column: 1 }, core_message!(LinearMemoryLimit));
    }
    for function in &functions {
        if !function.name.contains("::") && crate::stdlib::is_private(&function.name) {
            return error(
                function.span,
                core_message!(ConflictingBuiltin, function.name),
            );
        }
    }
    let runtime = crate::stdlib::functions();
    let function_count = (functions.len() + runtime.len()) as u32;
    let functions = functions.iter().chain(runtime);
    let mut signatures = HashMap::with_capacity(function_count as usize);
    for (i, f) in functions.clone().enumerate() {
        if signatures.contains_key(f.name.as_str()) {
            return error(
                f.span,
                core_message!(DuplicateOrBuiltinFunction, f.name),
            );
        }
        signatures.insert(
            f.name.as_str(),
            Signature {
                index: i as u32,
                params: &f.params,
                is_void: f.is_void,
                scalar: f.scalar,
                variadic: f.variadic,
            },
        );
    }
    let main = match signatures.get("main") {
        Some(m)
            if m.params.is_empty() && !m.is_void && !m.variadic
                && m.scalar.wasm() == Scalar::Int.wasm() =>
        {
            m.index
        }
        _ => {
            return error(
                Span { line: 1, column: 1 },
                core_message!(ExpectedMain),
            );
        }
    };
    let mut data = Data {
        start: strings_start,
        bytes: vec![],
    };
    for initializer in &mut initializers {
        if let FileValue::String(text, delta) = &initializer.value {
            let address = data.string(text)?.wrapping_add(*delta);
            initializer.value = FileValue::Address(address);
        }
    }
    let mut indirect_types = vec![];
    let mut bodies = vec![];
    for f in functions.clone() {
        let body = Generator::new(&signatures, &mut indirect_types, &mut data, f).generate(f, emit)?;
        if emit {
            bodies.push(body);
        }
    }
    // The shared traversal still checks calls, frames and static addresses.
    if !emit {
        return Ok(Vec::new());
    }
    bodies.push(allocation_body(function_count + 3));
    bodies.push(deallocation_body());
    let strings_len = data.bytes.len() as i32;
    let static_end = (strings_start + strings_len + 15) & !15;
    bodies.push(initialize_body(static_end, &mut data, &initializers));
    bodies.push(try_allocation_body());
    let exported_main = if let Some(cleanup) = exit_cleanup {
        // The source main has already unwound and left its exit status on the
        // operand stack. Allow calls made by static destructors to run normally.
        let mut entry = vec![0];
        op_index(&mut entry, 0x10, main);
        entry.extend([0x41, 0, 0x24, 2]);
        op_index(&mut entry, 0x10, signatures[cleanup].index);
        entry.push(0x0b);
        bodies.push(entry);
        function_count + 4
    } else {
        main
    };
    let mut module = b"\0asm\x01\0\0\0".to_vec();
    let mut types = vec![];
    uleb(&mut types, FUNCTION_TYPE_BASE + function_count + indirect_types.len() as u32);
    types.extend([
        0x60, 1, 0x7e, 1, 0x7f, // allocate: (i64) -> i32
        0x60, 1, 0x7f, 1, 0x7f, // deallocate: (i32) -> i32
        0x60, 1, 0x7f, 0, // initialize: (i32) -> ()
    ]);
    for f in functions {
        types.push(0x60);
        uleb(
            &mut types,
            (f.params.len() + usize::from(f.variadic)) as u32,
        );
        types.extend(f.params.iter().map(|param| param.scalar.wasm()));
        if f.variadic {
            types.push(0x7f);
        }
        types.push(if f.is_void { 0 } else { 1 });
        if !f.is_void {
            types.push(f.scalar.wasm());
        }
    }
    for sig in &indirect_types {
        types.push(0x60);
        uleb(&mut types, sig.params.len() as u32);
        types.extend(sig.params.iter().map(|t| t.wasm()));
        types.push(u8::from(sig.result.is_some()));
        if let Some(result) = sig.result {
            types.push(result.wasm());
        }
    }
    section(&mut module, 1, types);
    let mut funcs = vec![];
    uleb(&mut funcs, bodies.len() as u32);
    for i in 0..function_count {
        uleb(&mut funcs, FUNCTION_TYPE_BASE + i);
    }
    funcs.extend([0, 1, 2, 0]);
    if exit_cleanup.is_some() {
        uleb(&mut funcs, FUNCTION_TYPE_BASE + main);
    }
    section(&mut module, 3, funcs);
    let mut table = vec![1, 0x70, 0];
    uleb(&mut table, function_count + 1);
    section(&mut module, 4, table);
    let mut memory = vec![1, 1, 0];
    uleb(&mut memory, MEMORY_BYTES as u32 / 65536);
    section(&mut module, 5, memory);
    let mut global = vec![6];
    for _ in 0..6 {
        global.extend([0x7f, 1, 0x41, 0, 0x0b]);
    }
    section(&mut module, 6, global);
    let mut exports = vec![5];
    name_bytes(&mut exports, "main");
    exports.push(0);
    uleb(&mut exports, exported_main);
    name_bytes(&mut exports, "memory");
    exports.extend([2, 0]);
    name_bytes(&mut exports, "stdio");
    exports.extend([3, STATIC_BASE]);
    name_bytes(&mut exports, "allocate");
    exports.push(0);
    uleb(&mut exports, function_count);
    name_bytes(&mut exports, "initialize");
    exports.push(0);
    uleb(&mut exports, function_count + 2);
    section(&mut module, 7, exports);
    let mut elements = vec![1, 0, 0x41, 1, 0x0b];
    uleb(&mut elements, function_count);
    for i in 0..function_count {
        uleb(&mut elements, i);
    }
    section(&mut module, 9, elements);
    section(&mut module, 12, vec![1]); // One passive data segment for memory.init.
    let mut code = vec![];
    uleb(&mut code, bodies.len() as u32);
    for b in bodies {
        uleb(&mut code, b.len() as u32);
        code.extend(b);
    }
    section(&mut module, 10, code);
    let mut segment = vec![1, 1];
    uleb(&mut segment, data.bytes.len() as u32);
    segment.extend(data.bytes);
    section(&mut module, 11, segment);
    Ok(module)
}

fn initialize_body(
    static_end: i32,
    data: &mut Data,
    initializers: &[FileInitializer],
) -> Vec<u8> {
    // The host calls this once on a fresh instance. The stack grows down from
    // base, leaving 16 bytes below the requested capacity so address 0 stays null.
    let mut code = vec![2, 1, 0x7e, 1, 0x7f]; // Locals: aligned base (i64), address (i32).
    code.extend([0x20, 0, 0xad, 0x42, 31, 0x7c, 0x42, 0x70, 0x83]); // align_up(stackBytes, 16) + 16
    code.extend([0x22, 1, 0x42]);
    sleb(&mut code, static_end + HEAP_BUCKET_BYTES + 65535);
    code.extend([0x7c, 0x42, 16, 0x88, 0xa7]); // Total pages, rounded up.
    code.extend([0x40, 0, 0x41, 0x7f, 0x46, 0x04, 0x40, 0x00, 0x0b]); // grow or trap

    code.extend([0x20, 1, 0xa7, 0x22, 2, 0x24, 0, 0x20, 2, 0x24, STATIC_BASE]);
    code.extend([0x20, 2]);
    constant(&mut code, static_end);
    code.extend([0x6a, 0x22, 2, 0x24, 4, 0x20, 2]);
    constant(&mut code, HEAP_BUCKET_BYTES);
    code.extend([0x6a, 0x24, 1]);

    code.extend([0x23, STATIC_BASE]);
    constant(&mut code, data.start);
    code.extend([0x6a, 0x41, 0]);
    constant(&mut code, data.bytes.len() as i32);
    code.extend([0xfc, 0x08, 0, 0]); // memory.init
    // Fresh linear memory supplies all implicit zero initialization.
    for initializer in initializers {
        code.extend([0x23, STATIC_BASE]);
        match &initializer.value {
            FileValue::Bits(bits) if initializer.scalar.size() == 8 => {
                code.push(0x42);
                encoding::sleb64(&mut code, *bits as i64);
            }
            FileValue::Bits(bits) => constant(&mut code, *bits as i32),
            FileValue::Address(offset) => {
                code.extend([0x23, STATIC_BASE]);
                constant(&mut code, *offset);
                code.push(0x6a);
            }
            FileValue::Bytes(bytes) => {
                // Array bytes share the passive segment without occupying a
                // second copy in the addressable string area.
                constant(&mut code, initializer.offset);
                code.push(0x6a);
                constant(&mut code, data.bytes.len() as i32);
                constant(&mut code, bytes.len() as i32);
                code.extend([0xfc, 0x08, 0, 0]); // memory.init
                data.bytes.extend_from_slice(bytes.as_bytes());
                continue;
            }
            FileValue::String(..) => unreachable!("string offsets were assigned before memory sizing"),
        }
        let (store, alignment) = match initializer.scalar.size() {
            1 => (0x3a, 0), // i32.store8
            2 => (0x3b, 1), // i32.store16
            4 => (0x36, 2), // i32.store
            8 => (0x37, 3), // i64.store
            _ => unreachable!(),
        };
        code.extend([store, alignment]);
        uleb(&mut code, initializer.offset as u32);
    }
    code.extend([0xfc, 0x09, 0, 0x0b]); // data.drop; end
    code
}

struct Generator<'a> {
    signatures: &'a HashMap<&'a str, Signature<'a>>,
    indirect_types: &'a mut Vec<IndirectSignature>,
    data: &'a mut Data,
    scopes: Vec<HashMap<String, Variable>>,
    code: Vec<u8>,
    slot_cursor: i32,
    frame_peak: i32,
    base: u32,
    result: u32,
    locals: u32,
    labels: Vec<Label>,
    is_void: bool,
    scalar: Scalar,
    main: bool,
    local_types: Vec<u8>,
    variadic_parameter: Option<u32>,
}
#[derive(Clone, Copy, PartialEq)]
enum Label {
    Other,
    Break,
    Continue,
}
impl<'a> Generator<'a> {
    fn new(
        signatures: &'a HashMap<&'a str, Signature<'a>>,
        indirect_types: &'a mut Vec<IndirectSignature>,
        data: &'a mut Data,
        f: &Function,
    ) -> Self {
        let base = (f.params.len() + usize::from(f.variadic)) as u32;
        Self {
            signatures,
            indirect_types,
            data,
            scopes: vec![HashMap::new()],
            code: vec![],
            slot_cursor: 0,
            frame_peak: 0,
            base,
            result: base + 1,
            locals: base + 2,
            labels: vec![],
            is_void: f.is_void,
            scalar: f.scalar,
            main: f.name == "main",
            local_types: vec![0x7f, f.scalar.wasm()],
            variadic_parameter: f.variadic.then_some(f.params.len() as u32),
        }
    }
    fn generate(mut self, f: &Function, emit: bool) -> Result<Vec<u8>> {
        for (i, param) in f.params.iter().enumerate() {
            let offset = self.declare_typed(&param.name, param.span, None, param.scalar)?;
            self.address(offset);
            self.local_get(i as u32);
            self.store_typed(param.scalar);
        }
        // Parameters and the outermost function block share one scope.
        if let StmtKind::Block(body) = &f.body.kind {
            for s in body {
                self.statement(s)?;
            }
        } else {
            self.statement(&f.body)?;
        }
        if !emit {
            return Ok(Vec::new());
        }
        let frame = (self.frame_peak + 15) & !15;
        let mut header = vec![];
        uleb(&mut header, self.local_types.len() as u32);
        for t in &self.local_types {
            header.push(1);
            header.push(*t);
        }
        header.extend([0x23, 0]);
        if frame == 0 {
            op_index(&mut header, 0x21, self.base);
        } else {
            op_index(&mut header, 0x22, self.base);
            constant(&mut header, frame);
            header.extend([0x6b, 0x24, 0]);
        }
        header.extend(&self.code);
        op_index(&mut header, 0x20, self.base);
        header.extend([0x24, 0]);
        if self.is_void {
            header.push(0x0b);
        } else {
            match f.scalar.wasm() {
                0x7e => header.extend([0x42, 0]),
                0x7d => header.extend([0x43, 0, 0, 0, 0]),
                0x7c => {
                    header.push(0x44);
                    header.extend(0f64.to_le_bytes());
                }
                _ => constant(&mut header, 0),
            }
            header.push(0x0b);
        }
        Ok(header)
    }
    fn reserve_slot(&mut self, bytes: u64, alignment: i32, span: Span) -> Result<i32> {
        if bytes > (FRAME_BYTES_MAX - self.slot_cursor) as u64 {
            return error(span, core_message!(FrameSizeOutOfRange));
        }
        self.slot_cursor = (self.slot_cursor + bytes as i32 + alignment - 1) & -alignment;
        self.frame_peak = self.frame_peak.max(self.slot_cursor);
        Ok(-self.slot_cursor)
    }
    fn declare_typed(
        &mut self,
        name: &str,
        span: Span,
        layout: Option<ArrayLayout>,
        scalar: Scalar,
    ) -> Result<i32> {
        if self.scopes.last().unwrap().contains_key(name) {
            return error(span, core_message!(DuplicateVariable, name));
        }
        let (bytes, alignment) = layout.map_or_else(
            || {
                let width = scalar.size();
                (width, width)
            },
            |array| (array.bytes, array.alignment),
        );
        let offset = self.reserve_slot(bytes as u64, alignment, span)?;
        self.scopes.last_mut().unwrap().insert(
            name.into(),
            Variable {
                offset,
                array: layout.is_some(),
                scalar,
            },
        );
        Ok(offset)
    }
    fn variable(&self, name: &str, span: Span) -> Result<Variable> {
        self.scopes
            .iter()
            .rev()
            .find_map(|s| s.get(name))
            .cloned()
            .ok_or_else(|| crate::Diagnostic {
                span,
                message: core_message!(UndeclaredVariable, name),
            })
    }
    fn temp(&mut self) -> u32 {
        self.temp_typed(Scalar::Int)
    }
    fn temp_typed(&mut self, t: Scalar) -> u32 {
        let n = self.locals;
        self.locals += 1;
        self.local_types.push(t.wasm());
        n
    }
}
