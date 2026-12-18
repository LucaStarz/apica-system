//! The files and the saved data.

use apica_common::bytecodes::{BuiltinFunctionBytecode, TypeBytecode};
use apica_common::constants::errors;
use apica_common::operations::builtins::functions::{arg, extract_str, extract_u64, uint_value};
use apica_common::operations::builtins::read_methods::string_list;
use apica_common::operations::serialize::serialize;
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::Value;
use crate::host::Host;
use crate::host::storage::store::fits;
use super::arguments::{bool_value, boolean, invalid, list_of, null, string, text_value};

/// Opened files and directories.
pub(super) fn file_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

        B::OpenFile => {
            let path = extract_str(arg(args, 0, "OpenFile")?, "OpenFile")?;
            let mode = extract_u64(arg(args, 1, "OpenFile")?, "OpenFile")?;
            uint_value(host.open_file(path, mode).map_err(|reason| file_error(reason, "OpenFile"))?)
        }
        B::CloseFile => {
            let id = extract_u64(arg(args, 0, "CloseFile")?, "CloseFile")?;
            if !host.close_file(id) {
                return Err(file_error(format!("Unknown file `{id}`: open it with `APICA::OpenFile`"), "CloseFile"));
            }
            Ok(Element::init(Value::Null))
        }
        B::ReadFile => {
            let id = extract_u64(arg(args, 0, "ReadFile")?, "ReadFile")?;
            let text = host.read_file(id).map_err(|reason| file_error(reason, "ReadFile"))?;
            Ok(Element::init(Value::string(text)))
        }
        B::ReadLine => {
            let id = extract_u64(arg(args, 0, "ReadLine")?, "ReadLine")?;
            let line = host.read_line(id).map_err(|reason| file_error(reason, "ReadLine"))?;
            Ok(Element::init(Value::String(line.map(Into::into))))
        }
        B::WriteFile | B::WriteLine => {
            let name = if bytecode == B::WriteFile { "WriteFile" } else { "WriteLine" };
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let text = extract_str(arg(args, 1, name)?, name)?;
            let result = if bytecode == B::WriteLine {
                host.write_file(id, &format!("{text}\n"))
            } else {
                host.write_file(id, text)
            };
            result.map_err(|reason| file_error(reason, name))?;
            Ok(Element::init(Value::Null))
        }
        B::FileExists => {
            let path = extract_str(arg(args, 0, "FileExists")?, "FileExists")?;
            bool_value(host.file_exists(path).map_err(|reason| file_error(reason, "FileExists"))?)
        }
        B::DeleteFile => {
            let path = extract_str(arg(args, 0, "DeleteFile")?, "DeleteFile")?;
            host.delete_file(path).map_err(|reason| file_error(reason, "DeleteFile"))?;
            Ok(Element::init(Value::Null))
        }
        B::ListFiles => {
            let directory = extract_str(arg(args, 0, "ListFiles")?, "ListFiles")?;
            let names = host.list_files(directory).map_err(|reason| file_error(reason, "ListFiles"))?;
            Ok(Element::init(string_list(names.into_iter().map(Value::string).collect())))
        }
        B::CreateDirectory => {
            let path = extract_str(arg(args, 0, "CreateDirectory")?, "CreateDirectory")?;
            host.create_directory(path).map_err(|reason| file_error(reason, "CreateDirectory"))?;
            Ok(Element::init(Value::Null))
        }

        B::RenameFile | B::CopyFile => {
            let name = if bytecode == B::RenameFile { "RenameFile" } else { "CopyFile" };
            let from = extract_str(arg(args, 0, name)?, name)?;
            let to = extract_str(arg(args, 1, name)?, name)?;
            let result = if bytecode == B::RenameFile { host.rename_file(from, to) } else { host.copy_file(from, to) };
            result.map_err(|reason| file_error(reason, name))?;
            Ok(Element::init(Value::Null))
        }
        B::DirectoryExists => {
            let path = extract_str(arg(args, 0, "DirectoryExists")?, "DirectoryExists")?;
            bool_value(host.directory_exists(path).map_err(|reason| file_error(reason, "DirectoryExists"))?)
        }
        B::GetFileSize => {
            let path = extract_str(arg(args, 0, "GetFileSize")?, "GetFileSize")?;
            uint_value(host.file_size(path).map_err(|reason| file_error(reason, "GetFileSize"))?)
        }
        _ => unreachable!("routed by the caller"),
    }
}

/// A `FileError` raised by `APICA::{func_name}`.
pub(crate) fn file_error(reason: impl std::fmt::Display, func_name: &str) -> Signal {
    Signal::error(errors::FILE_ERROR, format!("{reason} in `APICA::{func_name}`"))
}

/// Saved data, and files read or written in one call.
pub(super) fn data_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {

        // Files and data.
        B::SaveData => {
            let key = string(args, 0, name)?;
            let text = serialize(&arg(args, 1, name)?.value)?;
            let (store, path) = host.store().map_err(|reason| file_error(reason, name))?;
            store.set(key, text, &path).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::LoadData => {
            let key = string(args, 0, name)?;
            let default = arg(args, 1, name)?;
            let (store, _) = host.store().map_err(|reason| file_error(reason, name))?;
            Ok(match store.get(key) {
                Some(value) if fits(&value, &default.value) => Element::init(value),
                _ => default.clone(),
            })
        }
        B::DeleteData => {
            let key = string(args, 0, name)?;
            let (store, path) = host.store().map_err(|reason| file_error(reason, name))?;
            store.remove(key, &path).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::HasData => {
            let key = string(args, 0, name)?;
            let (store, _) = host.store().map_err(|reason| file_error(reason, name))?;
            bool_value(store.contains(key))
        }
        B::ListData => {
            let (store, _) = host.store().map_err(|reason| file_error(reason, name))?;
            list_of(TypeBytecode::String, store.keys().into_iter().map(Value::string).collect())
        }
        B::ReadAllText | B::ReadLines => {
            let path = string(args, 0, name)?;
            let bytes = host.read_bytes(path).map_err(|reason| file_error(reason, name))?;
            let text = String::from_utf8(bytes).map_err(|_| file_error(format!("`{path}` is not UTF-8 text"), name))?;
            if bytecode == B::ReadAllText {
                text_value(text)
            } else {
                list_of(TypeBytecode::String, text.lines().map(Value::string).collect())
            }
        }
        B::WriteAllText | B::AppendText => {
            let (path, text) = (string(args, 0, name)?, string(args, 1, name)?);
            host.write_bytes(path, text.as_bytes(), bytecode == B::AppendText).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::ReadBytes => {
            let bytes = host.read_bytes(string(args, 0, name)?).map_err(|reason| file_error(reason, name))?;
            list_of(TypeBytecode::UnsignedInt, bytes.into_iter().map(|b| Value::UnsignedInteger(Some(u64::from(b)))).collect())
        }
        B::WriteBytes => {
            let path = string(args, 0, name)?;
            let Value::List(list) = &arg(args, 1, name)?.value else {
                return Err(invalid("bytes", "expected a list of numbers", name));
            };
            let items = list.items.as_ref().ok_or_else(|| invalid("bytes", "the list is null", name))?;
            let bytes = items
                .iter()
                .map(|item| match item {
                    Value::UnsignedInteger(Some(b)) => u8::try_from(*b).ok(),
                    _ => None,
                })
                .collect::<Option<Vec<u8>>>()
                .ok_or_else(|| invalid("bytes", "expected numbers from 0 to 255", name))?;
            host.write_bytes(path, &bytes, false).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::DeleteDirectory => {
            let (path, recursive) = (string(args, 0, name)?, boolean(args, 1, name)?);
            host.delete_directory(path, recursive).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::GetFileModifiedTime => {
            uint_value(host.modified_time(string(args, 0, name)?).map_err(|reason| file_error(reason, name))?)
        }
        _ => unreachable!("routed by the caller"),
    }
}
