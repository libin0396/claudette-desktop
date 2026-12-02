# Claudee Desktop

Claudette 的独立 macOS 桌面客户端。首期面向 Apple Silicon 和 Intel Mac。Tauri 2 + Rust + React 19 + TypeScript + Vite + Tailwind；聊天走结构化 NDJSON，不解析终端输出。不改 Claudette 本体，也不替换现有 claude。

## M1：云端 Mock 验收

- 单窗口、选择本机项目、填写 SSH 主机、聊天、流式 Markdown、代码高亮、可折叠工具卡片。
- Rust 驱动 Sidecar 的 stdin/stdout；读取 stderr 的重连提示；识别授权请求并只允许一次或拒绝。不认识的 JSON 事件与额外字段由 Rust 原样转发。
- 内置资源保留四个发行文件及上游 MIT 许可证；macOS 根据本机架构选择对应可执行文件，Claudette 可以从同目录找到远端版本。
- Mock 只操作 README 带固定标记的临时项目。测试覆盖 React DOM → Rust 桥 → 真正的 Mock 子进程，并确认允许和拒绝的文件结果。不是 macOS WebView 或真实 SSH 的验收。
- M2 提供本机配置与诊断向导。历史会话、断线恢复和安装包属于后续里程碑。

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
3. 执行 `npm run tauri dev`。首次启动时，用向导选择或填写可信 SSH 主机。通过诊断后选择本机测试项目并连接。运行「列出当前目录文件并总结 README」，核对流式输出、Read 卡片和客户端实际工作目录。
4. 验证批准与拒绝时只使用临时项目。目录选择不是系统沙箱：远端可读提供给它的项目；批准的命令以本机用户权限运行。

开启 CLAUDETTE_BIN 可在 **debug** 构建中指定 Mock Sidecar 绝对路径；发行构建会忽略该覆盖。Mock 使用主机 mock 及以 “# Synthetic Claudee M1 fixture” 起头的 README。macOS 无界面时仍可跑上述云端测试。

### M2 配置与诊断

主机和浏览器模式保存在 `~/.config/claudette/config.toml`。主界面会预填已保存的主机，也可随时从「配置 / 诊断」重开向导。

1. 选择 `~/.ssh/config` 中的主机别名或手动输入。保存只更新 `host` 和 `browser`。
2. 运行检测。向导先检查 SSH 能否免交互登录，再运行随附的 `claudette +doctor`。SSH 失败时可打开终端确认指纹或处理密钥，然后重试。Claudette 可能向选定主机安装或更新其远端 helper。
3. 选择 `managed` 或 `installed` 时可打开经远端联网的浏览器，也可直接进入主界面。`none` 跳过浏览器。聊天子进程沿用 M1 的禁用浏览器与凭据转发设置，显式启动的登录浏览器使用保存的模式。

### 协议来源与验证边界

依据 [Claudette v0.3.0 SDK](https://github.com/libin0396/claudette/blob/9619cd668f625bdcb1f47504022485a3fa11078a/src/sdk.rs)、[转发实现和测试](https://github.com/libin0396/claudette/blob/9619cd668f625bdcb1f47504022485a3fa11078a/src/relay.rs) 和 [Claude Code CLI](https://code.claude.com/docs/en/cli-reference)。macOS 已验证通过 SHA-256 校验的 v0.3.0 sidecar 可执行。实际探测在目标缺少远端依赖时退出，返回 0 个 NDJSON 帧。成功对话的真实协议仍待可用的 Claude Code 测试机验证。

远端部署并登录后，可在隔离的 HOME 和合成项目中运行探测。将 `CLAUDETTE_HOST` 设为已验证的 SSH 别名，并设置 `CLAUDEE_PROBE_ISOLATED=1`。探测会禁用本地凭据转发和浏览器。从仓库运行 `node scripts/probe-claudette.mjs <本机架构的-sidecar-绝对路径> <合成项目目录>`。探测仅打印字段结构；收到初始化应答、文本增量、ID 匹配的工具调用与结果、成功结束帧才算通过。

前端没有通用 Shell 执行权限。发行构建从应用资源选择 Sidecar，开发模式检查源码目录内同一组四平台文件。Rust 拒绝 SSH 选项式主机输入，禁用本机 Claude 凭据自动转发和额外 MCP。首次信任主机指纹由用户在终端确认。

[上游 Claudette 发布和校验值](https://github.com/oshinop/claudette/releases/tag/v0.3.0)
