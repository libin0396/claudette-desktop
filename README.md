# Claudee Desktop

Claudette 的独立 macOS 桌面客户端。首期面向 Apple Silicon 和 Intel Mac。Tauri 2 + Rust + React 19 + TypeScript + Vite + Tailwind；聊天走结构化 NDJSON，不解析终端输出。不改 Claudette 本体，也不替换现有 claude。

## M1：云端 Mock 验收

- 单窗口、选择本机项目、填写 SSH 主机、聊天、流式 Markdown、代码高亮、可折叠工具卡片。
- Rust 驱动 Sidecar 的 stdin/stdout；读取 stderr 的重连提示；识别授权请求并只允许一次或拒绝。不认识的 JSON 事件与额外字段由 Rust 原样转发。
- 内置资源保留四个发行文件及上游 MIT 许可证；macOS 根据本机架构选择对应可执行文件，Claudette 可以从同目录找到远端版本。
- Mock 只操作 README 带固定标记的临时项目。测试覆盖 React DOM → Rust 桥 → 真正的 Mock 子进程，并确认允许和拒绝的文件结果。不是 macOS WebView 或真实 SSH 的验收。
- M2 配置向导、M3 历史/恢复和实际断线、M4 安装包尚未开始。没有发布 .app 或 .dmg。

### 在开发机复测

根目录执行（Node 22+、Rust 1.88+；锁定测试已在 Linux 用 Node 24 与 Rust 1.98.1 验证）：

    npm ci
    cargo check --locked --all-targets --features mock-bridge --manifest-path src-tauri/Cargo.toml
    cargo test --locked --features mock-bridge --manifest-path src-tauri/Cargo.toml
    cargo build --locked --features mock-bridge --manifest-path src-tauri/Cargo.toml --bin claudee-mock-bridge
    npm run build
    npm test

不需要私人 SSH、账号、真实凭据，不使用 GitHub Actions。npm test 依赖上一步生成的 Mock 桥。

### 在 macOS 联调

1. 安装 Apple 命令行工具、Node 和 Rust，仅开发机需要。先用无敏感数据的项目和你信任、已完成授权登录的 Claudette 远端。
2. 运行 npm ci 和 sh scripts/fetch-claudette.sh。脚本把四个固定 v0.3.0 发行文件下载到同一目录，逐个验证 SHA-256 后才就位。也可以把 CLAUDETTE_ENGINE_DIR 指向四文件的现有缓存。
3. 执行 npm run tauri dev，选项目并填写可信 SSH 别名；现阶段 SSH 必须已核对主机指纹并可非交互登录。运行「列出当前目录文件并总结 README」，核对流式输出、Read 卡片和客户端实际工作目录。
4. 验证批准与拒绝时只使用临时项目。目录选择不是系统沙箱：远端可读提供给它的项目；批准的命令以本机用户权限运行。

开启 CLAUDETTE_BIN 可在 **debug** 构建中指定 Mock Sidecar 绝对路径；发行构建会忽略该覆盖。Mock 使用主机 mock 及以 “# Synthetic Claudee M1 fixture” 起头的 README。macOS 无界面时仍可跑上述云端测试。

### 协议来源与验证边界

依据 [Claudette v0.3.0 SDK](https://github.com/libin0396/claudette/blob/9619cd668f625bdcb1f47504022485a3fa11078a/src/sdk.rs)、[转发实现和测试](https://github.com/libin0396/claudette/blob/9619cd668f625bdcb1f47504022485a3fa11078a/src/relay.rs) 和 [Claude Code CLI](https://code.claude.com/docs/en/cli-reference)。云端真实 Claudette 以 stream-json 启动时，Unix socket 返回 EPERM，stdout 为零，未把 Mock 的数据当成真实输出。scripts/probe-claudette.mjs 留待隔离远端作实际字段探测，仅打印结构不打印对话内容。

前端没有通用 Shell 执行权限。Rust 仅从应用资源（或显式 debug 环境）选择 Sidecar，拒绝 SSH 选项式主机输入，并禁用本机 Claude 凭据自动转发和额外 MCP。M1 无额外配置写入、自动接受主机指纹或使用账户密码。

[上游 Claudette 发布和校验值](https://github.com/oshinop/claudette/releases/tag/v0.3.0)
