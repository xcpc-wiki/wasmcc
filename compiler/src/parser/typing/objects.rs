use super::*;

pub(super) type FileScope<'a> = HashMap<&'a str, FileBinding>;

#[derive(Clone, Copy)]
pub(super) struct FileBinding {
    pub(super) ty: Type,
    pub(super) constant: bool,
    pub(super) index: usize,
}

struct Object {
    ty: Type,
    source: SourceType,
    span: Span,
    internal: bool,
    tentative: bool,
    initialized: bool,
}

pub(super) struct FileLayout {
    pub(super) bindings: Vec<FileBinding>,
    pub(super) offsets: Vec<Option<i32>>,
    pub(super) end: i32,
}

pub(super) fn layout(
    items: &mut [FileItem],
    signatures: &HashMap<String, Signature>,
    #[cfg(feature = "lsp")] mut queries: Option<&mut crate::symbols::operators::Queries>,
) -> Result<FileLayout> {
    // Resolve declarations in order, then assign storage once per object.
    // An earlier extern can name a later definition without making it visible early.
    let mut scope = FileScope::new();
    let mut objects: Vec<Object> = vec![];
    let mut bindings = vec![];
    for item in items {
        let FileItem::Object(file) = item else { continue };
        let span = file.declaration.span;
        if signatures.contains_key(&file.declaration.name)
            || crate::stdlib::is_private(&file.declaration.name)
        {
            return error(span, core_message!(ConflictingFileName, file.declaration.name));
        }
        let previous = scope.get(file.declaration.name.as_str()).copied();
        let mut lower = Lower::new(
            signatures,
            &scope,
            None,
            #[cfg(feature = "lsp")]
            queries.as_deref_mut(),
        );
        let mut ty = lower.file_object_type(file, previous.map(|binding| binding.ty))?;
        let name = file.declaration.name.as_str();
        let initialized = file.declaration.init.is_some();
        let tentative = !initialized && file.storage != FileStorage::Extern;
        let index = if let Some(previous) = previous {
            let object = &mut objects[previous.index];
            if object.source != file.declaration.ty {
                return error(span, core_message!(ConflictingObjectType, name));
            }
            ty = match (object.ty, ty) {
                (old, new) if old == new => new,
                (Type::IncompleteArray(..), new @ Type::Array(..)) => new,
                (old @ Type::Array(..), Type::IncompleteArray(..)) => old,
                _ => return error(span, core_message!(ConflictingObjectType, name)),
            };
            if file.storage != FileStorage::Extern
                && object.internal != (file.storage == FileStorage::Static)
            {
                return error(span, core_message!(ConflictingObjectLinkage, name));
            }
            if initialized && object.initialized {
                return error(span, core_message!(DuplicateObjectDefinition, name));
            }
            object.ty = ty;
            object.tentative |= tentative;
            object.initialized |= initialized;
            previous.index
        } else {
            let index = objects.len();
            objects.push(Object {
                ty,
                source: file.declaration.ty,
                span,
                internal: file.storage == FileStorage::Static,
                tentative,
                initialized,
            });
            index
        };
        if tentative && objects[index].internal && matches!(ty, Type::IncompleteArray(..)) {
            return error(span, core_message!(IncompleteObjectType));
        }
        let binding = FileBinding { ty, constant: file.declaration.ty.constant, index };
        scope.insert(name, binding);
        bindings.push(binding);
    }

    let mut end = crate::wasm::STDIO_BYTES;
    let mut offsets = Vec::with_capacity(objects.len());
    for object in objects {
        if !object.tentative && !object.initialized {
            offsets.push(None);
            continue;
        }
        let (bytes, alignment) = match object.ty {
            Type::Array(_, layout, _) => (layout.bytes, layout.alignment),
            // A tentative external array still incomplete at end of file has one element.
            Type::IncompleteArray(scalar, _) => (scalar.size(), scalar.size()),
            ty => {
                let size = ty.physical(object.span)?.size();
                (size, size)
            }
        };
        let offset = (end + alignment - 1) & !(alignment - 1);
        if bytes > crate::wasm::STATIC_BYTES_MAX - offset {
            return error(object.span, core_message!(LinearMemoryLimit));
        }
        end = offset + bytes;
        offsets.push(Some(offset));
    }
    Ok(FileLayout { bindings, offsets, end })
}

impl Lower<'_> {
    fn file_object_type(&mut self, file: &mut FileObject, previous: Option<Type>) -> Result<Type> {
        let declaration = &mut file.declaration;
        let scalar = declaration.ty.argument.scalar();
        let length = match &mut declaration.length {
            Some(ArrayBound::Expression(bound)) => {
                let ty = self.expression(bound)?;
                match ty {
                    Type::Number(scalar) if !scalar.is_float() => calls::integer_constant(bound)
                        .and_then(|length| u64::try_from(length).ok())
                        .filter(|&length| length != 0),
                    _ => None,
                }
                .ok_or_else(|| crate::Diagnostic {
                    span: bound.span,
                    message: core_message!(InvalidArrayLength),
                })?
            }
            Some(ArrayBound::Incomplete) => {
                if let Some(Type::Array(_, layout, _)) = previous {
                    layout.length as u64
                } else if let Some(init) = &declaration.init {
                    let count = if let Some((text, _)) = array_string(scalar, init) {
                        text.len() + 1
                    } else {
                        init.len()
                    };
                    if count == 0 {
                        return error(declaration.span, core_message!(InvalidArrayLength));
                    }
                    count as u64
                } else {
                    return Ok(Type::IncompleteArray(scalar, declaration.ty.constant));
                }
            }
            Some(ArrayBound::Layout(_)) => unreachable!(),
            None => return Ok(Type::source(declaration.ty)),
        };
        let width = scalar.size();
        if length > (crate::wasm::STATIC_BYTES_MAX / width) as u64 {
            return error(declaration.span, core_message!(LinearMemoryLimit));
        }
        Ok(Type::Array(
            scalar,
            ArrayLayout {
                length: length as usize,
                bytes: length as i32 * width,
                alignment: width,
            },
            declaration.ty.constant,
        ))
    }

    pub(super) fn initialize_object(
        &mut self,
        ty: Type,
        offset: i32,
        span: Span,
        initializers: &mut [Expr],
        output: &mut Vec<FileInitializer>,
    ) -> Result<()> {
        let expected = if let Type::Array(scalar, layout, _) = ty {
            if scalar.is_char()
                && let [Expr { kind: ExprKind::Text(text), span }] = initializers
            {
                if text.len() > layout.length {
                    return error(*span, core_message!(ArrayStringTooLong));
                }
                if !text.is_empty() {
                    output.push(FileInitializer {
                        offset,
                        scalar,
                        value: FileValue::Bytes(std::mem::take(text)),
                    });
                }
                return Ok(());
            }
            if initializers.len() > layout.length {
                return error(span, core_message!(TooManyInitializers));
            }
            Type::Number(scalar)
        } else {
            ty
        };
        let scalar = expected.physical(span)?;
        for (i, expr) in initializers.iter_mut().enumerate() {
            let actual = self.expression(expr)?;
            self.compatible(expected, actual, expr)?;
            let value = super::static_values::value(expr, expected).ok_or_else(|| crate::Diagnostic {
                span: expr.span,
                message: core_message!(StaticInitializerConstant),
            })?;
            if !matches!(value, FileValue::Bits(0)) {
                output.push(FileInitializer { offset: offset + i as i32 * scalar.size(), scalar, value });
            }
        }
        Ok(())
    }
}

fn array_string(scalar: Scalar, init: &[Expr]) -> Option<(&str, Span)> {
    let [Expr { kind: ExprKind::Text(text), span }] = init else { return None };
    scalar.is_char().then_some((text, *span))
}
