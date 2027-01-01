# rustcc.cn「大家的项目」发布稿

**发布状态**：✅ 已发布 RustCC — <https://rustcc.cn/article?id=78de5216-a279-4ab9-9fbe-0e93574da957>

**标题**：deltajson：永不失败的流式部分 JSON 解析器（LLM tool-call 流式参数）+ 调试器 djdb

---

看到 Rust 日报的投稿方式是发在论坛标题注明投稿，特来分享一个自己做的 Rust 小库，也欢迎收录日报。

## 它是干什么的

LLM 的工具调用参数不是一次性给的，是流式分片（delta）过来的——任意时刻手上的 JSON 都是半截的：

```
{"path": "src/ma
```

字符串没闭合、括号没配平、数字可能还得接着长。常规解析器直接报错；大多数 harness 就只能攒完整串再反复重解析（O(n²)），而且模型没说完之前 UI 什么都显示不了。

**deltajson** 就吃这个输入：

- `feed(&[u8])` 永不失败、不 panic（`#![forbid(unsafe_code)]`）——块边界切在多字节 UTF-8、`\uXXXX` 转义、代理对、数字中间都没问题
- `snapshot()` 任意时刻给"当前最好的完整值"：开着的容器自动闭合，未闭合的标量/键值对直接丢弃（不编造）
- `finish()` 才做严格校验（恰好一个完整合法的 JSON 文档）
- 事件流（`event_refs()` 借用视图 + `drain_events()`）：适合做 token 级 UI 实时渲染，或者"键一齐全就提前分发工具"（speculative dispatch）
- v0.5 新加了 `ToolCallStream` 多调用累加器 + `deltajson-openai` / `deltajson-anthropic` 两个适配 crate（按 index 路由碎片、一次处理一轮并行的多个 tool call）
- `djdb`：基于 ratatui 的终端调试器，一个 chunk 一个 chunk 单步喂，实时看事件批、快照树（带"哪些字段被丢弃/谁在 pending/深度超限"诊断标记）和 `stop_reason`

## 数字

- 2 个性质测试 × 100 万例 = 200 万+ 性质测试（任意合法 JSON × 任意切分 ≡ serde_json）、JSONTestSuite 283 fixtures、fuzz 40 万+ 次无 panic
- 对"累积重解析"朴素实现：7 字节小块下 19.7×，32 KiB 块下 11.7×（单核 ~7 GiB/s）

## 试试看

```bash
cargo add deltajson
cargo install deltajson-tui && djdb --sample
```

- crates.io: https://crates.io/crates/deltajson
- GitHub: https://github.com/dz3ai/deltajson
- Gitee 镜像: https://gitee.com/devdz/deltajson
- docs.rs: https://docs.rs/deltajson

设计记录（ADR）也放在仓库 `docs/superpowers/` 里。目前是 v0.5.0，0.x 阶段 API 可能还会动，欢迎轻拍、提 issue。如果觉得适合收录 Rust 日报，谢谢！
