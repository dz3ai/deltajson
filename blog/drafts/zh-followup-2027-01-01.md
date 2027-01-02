# 跟进帖：deltajson 跨年版更新（v0.6 系列 + djdb 修复）

**标题**：deltajson 跨年版：解析器现在会告诉你“为什么”坏了

**标签**：Rust、LLM

**发布状态**：✅ 已发布掘金（2027-01-01）— <https://juejin.cn/post/7725640620458688562>

---

> 上个月写过一篇[《LLM 传来的 tool call 参数都是半截 JSON》](https://juejin.cn/post/7723573279244369920)，介绍了我写的 Rust 流式部分 JSON 解析库 deltajson 和配套调试器 djdb。元旦这天给全家桶升了一波级：解析器会报告"流为什么坏了"了，djdb 的 `--help` 不再 panic，连 crates.io 页面空白半年多的老毛病也治了。这篇把几个更新一口气说清楚。

## 一、快照诊断升级：不只说丢了什么，还说为什么（v0.6.0）

之前的 `SnapshotDiagnostics` 能告诉你快照里**丢了哪些字段**（`dropped_pairs`）、**深度上限有没有触发**（`depth_capped`）。但如果流是"中毒"停下来的——语法错、冒出来第二个顶层 JSON、或者顶层值后面跟了垃圾——它只会沉默。信息其实一直在状态机里，就是没暴露出来。

现在加了：

```rust
pub enum PoisonKind {
    MultipleTopLevel,  // 第一个顶层值后面又来了一个
    Trailing,          // 顶层值完成后跟了非空白内容
    Syntax,            // 结构性语法错误，解析器冻结在最后一个合法状态
}
// SnapshotDiagnostics 新增字段：
pub poison: Option<PoisonKind>,
```

用起来就是：

```rust
let mut p = Parser::new();
p.feed(br#"{"a": 1, "b": x}"#);
let (value, diag) = p.snapshot_with_diagnostics();
assert_eq!(value, serde_json::json!({"a": 1}));          // 冻结前的好内容还在
assert_eq!(diag.dropped_pairs, vec!["$.b".to_string()]);  // 没写完的 b 丢了
assert_eq!(diag.poison, Some(PoisonKind::Syntax));        // 为什么坏：语法错
```

一个设计决策说一下：**深度上限触发了不算 poison**，还是走 `depth_capped`。因为"模型发了垃圾"和"你 cap 设太低"是两种完全不同的问题，混在一个枚举里就没法区分了。

这个字段顺着 `ToolCallStream` 的冻结诊断自动可用，适配层（OpenAI / Anthropic）不用改任何代码。

**诚实的 semver**：给公共结构体加字段，对穷举构造就是 breaking，所以老老实实 0.5 → 0.6.0，没有偷偷塞进 0.5.x。下游要升级的话，构造 `SnapshotDiagnostics` 字面量的地方补个 `poison: None`（或者用 `..Default::default()`）就行。

## 二、djdb 0.1.3：`--help` 不再 panic 了

上一版有个好笑的 bug：`djdb --help` 会直接 panic——

```
thread 'main' panicked: cannot read --help: No such file or directory
```

原因是参数解析的兜底分支把**任何**不认识的参数都当文件路径去读，`--help` 自然成了"读一个叫 --help 的文件"。这版修了：`--help`/`-h` 打印用法，`--version`/`-V` 打印版本，什么参数都不带也给出干净提示（exit 2）而不是炸栈。顺手抽了个 `parse_cli` 出来，8 个单测伺候。

升级：

```sh
cargo install deltajson-tui --force
```

## 三、文档补齐（v0.6.1）：docs.rs 首屏能学了

检查了一遍发现 core 的 doc example 只有 `Parser` 一处，`ToolCallStream`、`SnapshotDiagnostics` 这些主打类型全是裸的。补齐了三处（crate 首屏、多调用累加器、毒化诊断），全部写成 doctest——**CI 会跑，示例永远不会腐烂**。docs.rs 上现在打开就能照抄。

## 四、坦白一个藏了半年的 packaging 失误（v0.6.2）

有朋友发现 crates.io 上 deltajson 的页面没有 README。一查——**四个 crate 的页面从 0.1.0 起就全是空的**。

原因是个 workspace 的经典坑：根目录的 `README.md` 属于仓库，不属于任何发布包。`cargo publish` 打包的是成员目录（`deltajson/`、`deltajson-tui/`…），成员目录里既没有自己的 README，`Cargo.toml` 也没声明 `readme` 字段。这版给四个成员各写了一份 crate 级 README 并补上字段，crates.io 页面终于正常了。

验证方法也记一下，因为这里面有坑：crate 级 API 的 `readme_url` 字段会骗人，网页又是 JS 渲染的 grep 不到。**唯一可靠**的是：

```sh
curl -sL https://crates.io/api/v1/crates/deltajson/0.6.2/readme
# 缺失返回 NoSuchKey；存在返回渲染后的 HTML
```

## 附：门禁自己抓了自己的 bug

发版过程中还发现 release-check 脚本（"CI 不绿不许打 tag"的门禁）的工作流过滤太松，`--workflow CI` 会先匹配到 Gitee 镜像 run——也就是说 CI 还在跑的时候门禁可能被错误放行。已改成按文件名 `ci.yml` 精确匹配。门禁不可信比没门禁更糟，这类问题值得当天修。

## 版本矩阵与升级

| crate | 版本 | 说明 |
|---|---|---|
| deltajson | **0.6.2** | poison 诊断 + 文档 + README |
| deltajson-tui (djdb) | **0.1.4** | --help 修复 + README |
| deltajson-openai | **0.1.2** | README |
| deltajson-anthropic | **0.1.2** | README |

```toml
[dependencies]
deltajson = "0.6"           # 或按需：
deltajson-openai = "0.1"    # async-openai 适配
deltajson-anthropic = "0.1" # Anthropic SSE 适配
```

djdb 单独装：`cargo install deltajson-tui --force`。

仓库：[GitHub](https://github.com/dz3ai/deltajson) · [Gitee](https://gitee.com/devdz/deltajson) · [文档](https://docs.rs/deltajson)。路线图上还挂着 rmcp 适配、djdb 回放/断点、PyO3 绑定——有真实需求的欢迎来提 issue，需求优先级就是开发顺序。

2027 年了，祝你流式解析永不失败。🎉
