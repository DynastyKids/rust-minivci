# Jenkins 构建说明

流水线定义在仓库根目录的 `Jenkinsfile`（声明式 Pipeline，三个平台并行）。

## 节点准备

| 标签 | 系统 | 需要安装 | 产物 |
|---|---|---|---|
| `docker` | Linux | Docker（镜像由 `ci/linux.Dockerfile` 自动构建：Rust、MinGW、ARM/i686 交叉 GCC） | Windows x86/x64 (MinGW)、Linux x86/x64/arm64/armv7 |
| `windows` | Windows 10/11 x64 | rustup、Visual Studio Build Tools（勾选 C++ 桌面开发，以及 ARM64 编译工具） | Windows x86/x64/arm64 (MSVC)，并实际加载 32/64 位 DLL 跑测试 |
| `macos` | macOS | rustup、Xcode Command Line Tools | macOS 通用二进制 (arm64 + x86_64) |

标签名可以改成你自己节点的名字，只需改 `Jenkinsfile` 里的 `label`。没有某个平台的节点时，在 *Build with Parameters* 里取消勾选即可（macOS 默认不勾选）。

## 新建任务

1. Jenkins → 新建任务 → **Pipeline**（或 Multibranch Pipeline）。
2. Pipeline 定义选 *Pipeline script from SCM*，Git 地址填 `https://github.com/DynastyKids/rust-minivci.git`，私有仓库需添加凭据。
3. Script Path 保持 `Jenkinsfile`。
4. 需要的插件：Pipeline、Git、Docker Pipeline、Timestamper（Windows 节点还需 PowerShell 插件）。

## 每个阶段做什么

- **Linux + Windows (MinGW)**：`cargo test`、`cargo clippy -D warnings`、`scripts/build-all.sh`，归档 `dist/*.zip`。
- **Windows (MSVC)**：分别以 i686 和 x86_64 目标运行 `cargo test`（`tests/ffi.rs` 会通过 stdcall C ABI 真实加载 `mvci_j2534.dll`），然后 `scripts/build-windows.ps1` 打包三个架构；x64 和 ARM64 包里会附带 32 位 DLL（给 Techstream 用）。
- **macOS**：`cargo test` + `scripts/build-macos.sh`。

Cargo 依赖缓存放在名为 `cargo-registry` 的 Docker 卷里，第二次构建会快很多。
