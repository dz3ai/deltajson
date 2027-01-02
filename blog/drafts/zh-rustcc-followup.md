# rustcc.cn「大家的项目」跟进帖

**标题**：deltajson 跨年版（v0.6）：流式解析快照现在会报告"为什么坏了"

**节点**：大家的项目

---

前阵子在本版[分享过](https://rustcc.cn/article?id=78de5216-a279-4ab9-9fbe-0e93574da957) deltajson——一个面向 LLM tool-call 流式参数的 Rust 解析库（永不失败的 `feed` / 任意前缀 `snapshot` / 严格 `finish`），外加 ratatui 写的调试器 djdb。跨年这几天升了一波级，把路线图上的诊断项做掉了，跟各位汇报一下。

## v0.6：快照诊断增加 poison 报告

之前的 `SnapshotDiagnostics` 能报告快照丢掉了哪些成员（`dropped_pairs`）和深度上限是否触发（`depth_capped`）。但如果流是被"毒化"停下的——语法错、第二个顶层文档、顶层值后的尾部垃圾——它没有说明原因。信息在状态机里一直存在（`Reason` 四个常量从早期就有），只是没接到公共 API 上。这版补上：

```rust
pub enum PoisonKind {
    /// 第一个顶层值完成后又出现了第二个顶层文档
    MultipleTopLevel,
    /// 顶层值完成后跟了非空白内容
    Trailing,
    /// 流中结构性语法错误；解析器冻结在最后合法状态
    Syntax,
}

pub struct SnapshotDiagnostics {
    // ...原有字段不变...
    /// 流不再正常解析的原因（深度上限不算，走 depth_capped）
    pub poison: Option<PoisonKind>,
}
```

实测行为：

```rust
let mut p = Parser::new();
p.feed(br#"{"a": 1, "b": x}"#);
let (value, diag) = p.snapshot_with_diagnostics();
assert_eq!(value, serde_json::json!({"a": 1}));           // 冻结前内容完整保留
assert_eq!(diag.dropped_pairs, vec!["$.b".to_string()]);  // 未完成的成员按规则丢弃
assert_eq!(diag.poison, Some(PoisonKind::Syntax));
```

一个取舍说明：深度上限触发**没有**放进 `PoisonKind`，而是保留独立的 `depth_capped` 布尔。"上游发了坏数据"和"下游自己把 cap 配低了"是两种需要不同处置的信号，合在一个枚举里会丢失这个区分。

`poison` 字段经 `ToolCallStream::snapshot_with_diagnostics(index)` 的冻结诊断自动可用，OpenAI / Anthropic 适配层零改动。

### Semver 说明

给公共结构体加字段对穷举字面量构造是 breaking，所以按 0.x 约定跳 minor：**0.5 → 0.6.0**。下游构造 `SnapshotDiagnostics` 字面量的地方需要补 `poison: None`（或 `..Default::default()`）。后续 0.6.1（补 doc examples）和 0.6.2（补 crates.io README）均为纯文档/打包变化。

## djdb 0.1.3：修了个好笑的 bug

上一版 `djdb --help` 会直接 panic——参数解析的兜底分支把所有未识别参数当文件路径读，于是"读取名为 --help 的文件"失败炸栈。这版修掉：`--help`/`-h` 打印用法、`--version`/`-V` 打印版本、无输入参数 exit 2 给提示。抽出 `parse_cli` 补了 8 个单测。

```sh
cargo install deltajson-tui --force   # 升级
```

## crates.io 页面 README 修复

也坦白一个藏了几个月的失误：四个 crate 在 crates.io 的页面从 0.1.0 起一直是空白——workspace 根目录的 `README.md` 不随成员 crate 打包，成员目录又没有自己的 README 和 `readme` 字段。这版每个成员都有了 crate 级 README。给同样用 workspace 的朋友提个醒：**发布面的呈现要用 `cargo package --list` 以发布视角检查**，仓库里有的东西不等于包里有的东西。

顺带一提 crates.io readme 的验证方法（里面也有坑）：crate 级 API 的 `readme_url` 会误报，页面又是 JS 渲染的 grep 不到；唯一可靠的是跟重定向：

```sh
curl -sL https://crates.io/api/v1/crates/<crate>/<version>/readme
# 缺失返回 NoSuchKey；存在返回渲染后的 HTML
```

## 版本矩阵

| crate | 最新 | 变化 |
|---|---|---|
| deltajson | 0.6.2 | poison 诊断（0.6.0）+ doc examples（0.6.1）+ README |
| deltajson-tui (djdb) | 0.1.4 | --help/--version 修复 + README |
| deltajson-openai | 0.1.2 | README |
| deltajson-anthropic | 0.1.2 | README |

```toml
[dependencies]
deltajson = "0.6"
```

仓库：[GitHub](https://github.com/dz3ai/deltajson) · [Gitee](https://gitee.com/devdz/deltajson) · [文档](https://docs.rs/deltajson) · [更新博文](https://juejin.cn/post/7725640620458688562)

路线图还挂着：rmcp 适配（等真实需求）、djdb 回放文件/断点（phase 2）、PyO3 绑定。有需求的欢迎来 issue 提，需求决定顺序。测试方面两个性质差分各 100 万例（200 万+）、JSONTestSuite 283 个、fuzz 40 万+ 次零 panic 的底盘没变，欢迎拍砖。
