# wasmcc 编译器

## 构建

在 `compiler/` 下执行：

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown
```

产物为 `target/wasm32-unknown-unknown/release/wasm_cc.wasm`。加 `--features lsp` 可启用语言服务。

## 支持范围

- C：基本类型、函数、数组、单级指针及 `stdio.h`、`stdlib.h`、`string.h`、`math.h` 等常用头文件的子集。
- C++：另支持常用类、模板、lambda，以及 `std::vector`、`std::string`、`std::map` 和 `std::sort` 等标准库功能。
- 每次编译一个源文件，`#include` 只查内置头。不兼容标准 C/C++ ABI。

## 调用接口

Rust：`compile_source(source, Language::C)` 或 `Language::Cpp`，成功返回 Wasm 字节，失败返回诊断。需要简体中文诊断时用 `compile_source_localized`。

Wasm：用 `allocate(len)` 分配输入并写入 UTF-8 源码，再调用 `compile(ptr, len, language)`（`0` 为 C，`1` 为 C++）。返回 `0` 表示成功，`1` 表示诊断。通过 `output_ptr()` / `output_len()` 复制 Wasm 字节或诊断 JSON（`line`、`column`、`message`），再用 `release(ptr, len)` 释放输入；下次编译会替换输出缓冲区。

生成的程序不使用 WASI。实例化后先调用一次 `initialize(stackBytes: i32)`，再用 `allocate(bytes: i64) -> i32` 分配 stdin、把字节写入 `memory`，设置输入范围，最后调用 `main() -> i32` 取得退出状态。C++ 全局动态初始化在首次进入 `main` 时运行，届时 stdin 已就绪。

导出的 `stdio` 是线性内存中的地址，指向八个小端 `i32`：stdin 的当前地址和结束地址（偏移 0、4），stdout 的地址、长度、容量（8、12、16），stderr 的地址、长度、容量（20、24、28）。空 stdin 可把两个字段都留为零。输出由程序拥有；运行结束或 trap 后从当前的 `memory` 分别读取两路输出，容量字段只由程序维护。参见[示例宿主](../web/runtime.ts)。

## 语言服务

在 `compiler/` 下运行 `cargo run --features lsp --bin wasm-cc-lsp`，以标准输入输出接入编辑器。支持单文件诊断、补全和符号查询。
