# V2EX「分享创造」发布稿

**标题**：开源了一个永不失败的流式 JSON 解析库 deltajson，还带了个 ratatui 写的调试器 djdb

**节点**：分享创造

---

写 agent harness 的时候被 LLM 的流式工具调用参数折磨疯了：模型吐出来的 tool_call arguments 是分片的，任意时刻都是半截 JSON：

```
{"path": "src/ma
```

普通解析器直接报错，只能"攒完整串再重解析"——块一多就是 O(n²)，而且模型没说完之前界面什么都不显示。

所以前阵子自己写了一个 Rust 库 **deltajson**，顺手把配套工具也做了：

- `feed(&[u8])` 永不失败也不 panic（`#![forbid(unsafe_code)]`），块边界切在 UTF-8 中间、`\uXXXX` 转义中间、代理对中间都行
- `snapshot()` 随时给出"当前最好的完整值"：没闭合的容器自动补上，没写完的字段直接丢掉（不瞎编）
- `finish()` 严格校验是否恰好一个完整 JSON
- 事件流可以逐 feed 拿 `StringChunk`/`ObjectKey` 这些，做实时渲染，或者键一齐全就提前调工具（speculative dispatch）
- 0.5 加了 `ToolCallStream` 多 tool-call 累加器 + `deltajson-openai` / `deltajson-anthropic` 适配（按 index 路由碎片）
- **`djdb`**：ratatui 三窗格终端调试器，`cargo install deltajson-tui && djdb --sample`，可以逐 chunk 单步喂，看事件批、快照树和诊断标记、`stop_reason`

**【配图：发帖时在编辑器里上传 `blog/assets/djdb-v2ex.png`，插在这行下面】**
（图注可用：`djdb --sample`，chunk 4/10 —— 快照里只有已完整流出的字段）

跑了下基准：对“累积重解析”这种朴素做法，7 字节小块 19.7×，32 KiB 块 11.7×（约 7 GiB/s 单核）。测试方面两个性质测试各 100 万例（200 万+）、JSONTestSuite 283 个、fuzz 40 万+ 次，零 panic。

- GitHub: https://github.com/dz3ai/deltajson
- Gitee 镜像: https://gitee.com/devdz/deltajson
- crates.io: https://crates.io/crates/deltajson
- docs.rs: https://docs.rs/deltajson

0.x 版本，API 可能还会动，欢迎轻拍、提 issue。另外想问下大家：如果做 Python 绑定（PyO3）或者 MCP（rmcp）适配，哪个更值得先做？

*本文部分内容包含 AI 辅助创作。*

