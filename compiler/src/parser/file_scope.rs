use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FileStorage {
    Default,
    Static,
    Extern,
}

pub(crate) struct FileObject {
    pub(crate) declaration: SourceDecl,
    pub(super) storage: FileStorage,
}

impl FileObject {
    #[cfg(feature = "lsp")]
    pub(crate) fn can_redeclare(&self, other: &Self) -> bool {
        let compatible_linkage = match other.storage {
            FileStorage::Extern => true,
            FileStorage::Static => self.storage == FileStorage::Static,
            FileStorage::Default => self.storage != FileStorage::Static,
        };
        compatible_linkage
            && self.declaration.ty == other.declaration.ty
            && self.declaration.length.is_some() == other.declaration.length.is_some()
    }
}

pub(crate) struct CompiledUnit {
    pub(crate) functions: Vec<Function>,
    pub(crate) static_end: i32,
    pub(crate) initializers: Vec<FileInitializer>,
}

pub(crate) struct FileInitializer {
    pub(crate) offset: i32,
    pub(crate) scalar: Scalar,
    pub(crate) value: FileValue,
}

pub(crate) enum FileValue {
    Bits(u64),
    Address(i32),
    String(String, i32),
    Bytes(String),
}

impl Parser {
    pub(super) fn file_storage(&mut self) -> Result<FileStorage> {
        let storage = if self.take("static") {
            FileStorage::Static
        } else if self.take("extern") {
            FileStorage::Extern
        } else {
            return Ok(FileStorage::Default);
        };
        if self.is("static") || self.is("extern") {
            return error(self.peek().span, core_message!(ConflictingStorageClass));
        }
        Ok(storage)
    }

    pub(super) fn register_file_name(&mut self, name: &str, span: Span) -> Result<()> {
        if self.aliases[0].contains_key(name) {
            return error(span, core_message!(ConflictingFileName, name));
        }
        if !self.file_names.contains(name) {
            self.file_names.insert(name.to_owned());
        }
        Ok(())
    }

    pub(super) fn file_object(
        &mut self,
        storage: FileStorage,
        ty: SourceType,
        name: String,
        span: Span,
    ) -> Result<FileObject> {
        if ty.argument == ArgumentType::VaList {
            return error(span, core_message!(UnsupportedFileObjectType));
        }
        let declaration = self.object_declarator(ty, name, span, true)?;
        Ok(FileObject { declaration, storage })
    }
}
