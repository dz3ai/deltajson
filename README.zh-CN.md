# deltajson

**为 LLM tool call 打造的流式 JSON 解析器——永不失败。**

[English](README.md) | 简体中文

LLM 的工具调用参数以**流式分片（delta）**到达：任意时刻你看到的 JSON 都是不完整的——字符串没闭合、括号没配平、数字可能还会继续增长。常规解析器会直接拒绝，而 deltajson 能解析它。

```rust
use deltajson::Parser;

let mut p = Parser::new();
// 分片可以切在任意位置：多字节字符中间、\uXXXX 中间、数字中间……
p.feed(b"{\"files\": [\"a.rs\", \"b.rs\"");
// 任意时刻取"当前最好的完整值"——开着的容器自动闭合，未写完的标量丢弃：
assert_eq!(p.snapshot(), serde_json::json!({"files": ["a.rs", "b.rs"]}));
p.feed(b"]}");
assert!(p.is_complete());
// 结束时严格校验：恰好一个完整合法的 JSON 文档。
assert_eq!(
    p.finish().unwrap(),
    serde_json::json!({"files": ["a.rs", "b.rs"]})
);
```

## 为什么

Agent harness 在模型→工具边界需要三件事，而现有 crate 没有同时满足的：

1. **增量**——按字节块喂入，不重复解析（O(n)，而不是按块数 O(n²)）。
2. **永不失败**——`feed` 对任何输入都不会报错也不会 panic（`#![forbid(unsafe_code)]`）；只有 `finish` 会返回错误。
3. **serde 兼容**——快照和最终值都是 `serde_json::Value`。

## 生态

本仓库是一个 Cargo workspace：

- **`deltajson/`** — 核心 crate
- **`deltajson-tui/`** — `djdb`：ratatui 交互式调试器（`cargo install deltajson-tui && djdb --sample`）
- **`deltajson-openai/`** — async-openai 适配器（0.43，仅 chat-completion-types，不拉 HTTP 栈）
- **`deltajson-anthropic/`** — Anthropic SSE 事件适配器（自带最小 serde wire types，无 SDK 依赖）

## 核心 API（0.5）

| 方法 | 作用 |
|---|---|
| `feed(&[u8])` | 喂下一块字节；永不失败 |
| `snapshot() -> Value` | 当前最好的完整值 |
| `snapshot_with_diagnostics() -> (Value, SnapshotDiagnostics)` | 外加诊断：被丢弃的键值对路径 / 深度上限 / pending 标量 |
| `event_refs() -> EventRefs` | 借用式零拷贝事件视图（每次 feed 一个批次） |
| `stop_reason()` | 解析为何停止（`"depth"/"syntax"/"multiple"/"trailing"`） |
| `finish() -> Result<Value, FinishError>` | 严格的流结束校验 |
| `deltajson::calls::ToolCallStream` | 按 index 路由的多 tool-call 累加器（v0.5 新增） |

## 性能与验证

- 对比"累积后反复重解析"的朴素方案：32 KiB 块 **11.7×**，7 字节小块 **19.7×**（单核 ~7 GiB/s，见 [BENCHMARKS.md](BENCHMARKS.md)）
- 200 万+ 性质差分（两个性质测试各 100 万例；任意合法 JSON × 任意切分 ≡ `serde_json`）
- JSONTestSuite 283 个 fixture 全过；fuzz 40 万+ 次无 panic

## 链接

- GitHub: https://github.com/dz3ai/deltajson
- Gitee 镜像: https://gitee.com/devdz/deltajson
- crates.io: https://crates.io/crates/deltajson
- docs.rs: https://docs.rs/deltajson
- 设计记录（ADR）: [`docs/superpowers/`](docs/superpowers/)
- 博客: https://dz3ai.github.io/blog/

## 许可证

MIT OR Apache-2.0
