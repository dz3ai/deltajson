# deltajson — 流式部分 JSON 解析库 设计文档

日期：2026-12-21
状态：待批准（approaches 已由用户选定：C 分阶段方案）

## 意图与为什么

LLM agent 循环中，模型输出的 tool-call 参数以**分片（delta）流式到达**，任意时刻手上的 JSON 都是语法不完整的（字符串未闭合、括号未配平）。普通解析器直接报错。

现有生态（2026-12 crates.io 实测）：

| crate | 下载量 | 问题 |
|---|---|---|
| partial-json-fixer | 48.4 万 | 批量修复字符串，非增量 |
| jsonrepair-rs | 18.1 万 | 通用 JSON 修复（引号/逗号/注释），非流式 |
| struson | 46.6 万 | 流式解析器，但遇截断即报错 |
| serde_json StreamDeserializer | 19 亿（serde_json） | 只支持多文档流，不支持前缀截断 |

**定位**："the streaming JSON parser for LLM tool calls — never fails"。
差异化组合 = **增量流式 + 永不失败 + serde 集成**，无现有 crate 同时具备三者。

动机：LLM agent tooling 是当前增长最快的 Rust 应用品类，工具调用参数永远以流式分片到达；生态里没有同时满足"增量流式 + 永不失败 + serde 集成"的解析器，本库填补该空位，并把语义决策（本文档与其后续版本）作为长期公开记录（ADR）维护。

## 目标 / 非目标 / 反目标

**目标（v0.1）**
1. 增量字节流输入：`feed(&[u8])`，正确处理任意块边界（UTF-8 多字节字符、`\uXXXX` 转义、跨 chunk 的任何 token）
2. `snapshot() -> serde_json::Value`：任意前缀的"最好的完整值"（自动闭合开着的字符串/容器）
3. `finish() -> Result<Value, FinishError>`：流结束时严格校验（缓冲区排空、容器配平）
4. **永不失败**：`#![forbid(unsafe_code)]`，feed 对任何输入不 panic、不返回 Err；只有 finish 才有错误
5. 差分/性质测试 + fuzz：任何合法 JSON 以任意方式切块，`finish()` 结果 ≡ `serde_json::from_str` 全文结果
6. 性质基准：对比朴素方案（累积全串+逐 chunk 重解析），展示 O(n²)→O(n)

**非目标（明确不做）**
- 通用 JSON 修复（修引号风格、尾逗号、注释、单引号）—— 那是 jsonrepair-rs 的地盘；本库只修"前缀截断"这一种不完整
- 供应商适配器（async-openai / rmcp / anthropic types）→ v0.3 起作为独立 crate
- Python 绑定（PyO3）→ 独立仓库
- CLI 工具、WASM/npm 构建 → 后续配套产物，v0.1 不做
- no_std 支持（serde_json 依赖所限）

**反目标（做到了也算失败）**
- 任何 panic 路径到达用户（malicious/随机输入 fuzz 必须全绿）
- snapshot() 在流式场景的 O(n²) 行为模式
- API 破坏性变更未遵循 semver

## 约束

- 语言 Rust，edition 2021，MSRV 1.75
- 唯一运行时依赖：serde_json（快照返回其 Value 类型；1.9 亿周下载，无生态摩擦）
- 深度上限默认 512（防栈溢出攻击面），可配置
- 发布名 `deltajson`（crates.io 已确认可用，2026-12-21）

## Approaches（已决策）

- **A. Repair-first**：只提供 feed/snapshot/finish，内部累积重解析。✔ 快 ✘ UI 实时渲染做不到、重解析 O(n²) 风险。
- **B. Event-first**：公开事件流 API 一步到位。✔ 差异化最大 ✘ API 过早暴露于不稳定状态，1.0 更慢。
- **C. 分阶段（用户已选）**：**内部从第一天起就是事件状态机**（架构不返工），v0.1 公开 API 只有 feed/snapshot/finish；事件枚举以不稳定形式存在（`#[doc(hidden)]` + 文档声明不保证 semver），v0.2 转正为公开 API 并稳定化。

## 已定的 how（用户决策或我提案后用户默认接受）

1. 独立仓库 `~/src/deltajson/`（用户确认 C 时一并接受）
2. v0.1 只做核心 crate：无适配器/绑定/CLI（用户确认 C 时一并接受）
3. crate 名 deltajson（本会话提案，用户未否决）

## 留给 builder 的技术设计（草案，builder 可细化实现、不可改 API 面）

### 事件枚举（内部，v0.1 不稳定）
```rust
pub enum Event {
    ObjectStart, ObjectKey(String), ObjectEnd,
    ArrayStart, ArrayEnd,
    StringChunk(String),   // 未闭合字符串的增量片段（owned，简化生命周期）
    StringDone(String),    // 闭合时给全值，便于直接用
    NumberDone(String),    // 保留原文，由 serde 侧转 f64/i64
    BoolDone(bool), NullDone,
    Truncated(String),     // 顶层值被截断放弃（如 max_tokens 中断）——语义 builder 细化
}
```

### 状态机结构
- 输入字节缓冲：`Vec<u8>` 存未消费字节；仅在存在完整 UTF-8 序列时推进（`str::from_utf8` 增量验证，不完整尾字节留缓冲）
- 子状态：Normal / InString / InEscape / InUnicodeEscape(u8 计数) / InNumber / 深度栈
- 深度栈存开容器信息：容器类型 + 已收到的键/值序列，供 snapshot 直接重构（不需要从事件流重建）
- 跨 chunk 状态：字符串内容、转义十六进制累计、数字尾部分别有缓冲

### 关键正确性点（builder 必须逐条处理并测试）
1. 块边界切在多字节 UTF-8 字符中间 → 尾字节留缓冲
2. 块边界切在 `\`、`\u00`、`1e`、`-`、`1.` 之后 → 子状态缓冲
3. 深度超限 → feed 侧策略（不 panic；文档化行为：忽略后续开容器还是 panic=forbidden，选前者并标记 truncated）
4. 顶层多文档：v0.1 语义 = 单文档；第二个顶层值出现时行为需定义（建议：finish 返回错误，snapshot 返回第一个）——builder 细化并测试
5. snapshot 与 finish 的一致性：finish 的 Value 必须等于"合法前缀的 snapshot 去掉闭合填充"

### fuzz/性质测试策略（正确性即卖点）
- proptest：`任意合法 JSON × 任意切块方式 → finish == serde_json::from_str(原文)`
- 差分：`snapshot(prefix) == 对该前缀做闭合操作的批处理 oracle`（oracle 由测试内实现）
- cargo-fuzz：`feed(任意字节)` 无 panic、无 OOM（深度/长度守卫）
- JSONTestSuite 语料纳入

### 基准（criterion）
- 朴素对照：逐 chunk `accumulate + serde_json::from_slice::<Value>` 失败重试
- 指标：总耗时、allocs/op、随 chunk 数的扩展曲线（证明 O(n) vs O(n²)）

### 仓库布局
标准 cargo lib：`src/{lib,parser,state,buffer,snapshot}.rs`、`tests/`、`fuzz/`、`benches/`；README 首屏放定位语 + 用法 + 路线图（v0.2 events / v0.3 适配器 / PyO3）。

### 发布检查单
`cargo test`（含 proptest 大样本）→ `cargo fuzz run` 各 target → criterion 出图 → docs.rs 干净构建 → **CI 绿色门禁：打 `v0.x` tag 前必须确认目标 commit 的 CI 全部通过（`scripts/release-check.sh`；红/未完成一律不打 tag、不 publish）** → 0.1.0 发布（严格 semver，1.0 前 API 标注稳定性等级）。完整清单见仓库根 `RELEASING.md`。

## Builder check 补充（2026-12-23，我自己以接手工程师视角审查后的裁定）

### 已定的语义 call（用户可否决）
1. **snapshot 键序**：不启用 serde_json 的 `preserve_order` feature（避免引入 indexmap，守住单依赖）；snapshot 的对象键序**不保证**（serde_json 默认 BTreeMap），差分测试一律做键序无关比较，文档明示。
2. **未闭合标量不进 snapshot**：截断发生在数字/字面量中间（如 `1.`、`tru`）时，该键值对在 snapshot 中**缺失**（不是 0/false 占位）；已闭合的字符串即便转义不完整也按已收内容呈现。
3. **feed 的稳定签名**：`pub fn feed(&mut self, chunk: &[u8])`（返回 `()`；事件留在内部，v0.1 不外泄），另加 `pub fn is_complete(&self) -> bool`。
4. **finish 消费 self**：`pub fn finish(self) -> Result<Value, FinishError>`；需要续用走 `reset(&mut self)`。
5. **反目标第 2 条澄清**：snapshot 每次调用按定义重建 Value（O(n) 一次），允许；禁止的是核心内部对同一字节反复重解析。UI 轮询模式的 cookbook 示例写明"按需 snapshot，不要每 chunk 一次"。

### 用户已回答（2026-12-23）
- **发布渠道**：暂无 crates.io 账号 → v0.1 验收降级为"发布就绪"（`cargo publish --dry-run` 通过）；crates.io 首版发布移入后续里程碑。
- **托管**：仓库推 GitHub（`deltajson`，git 历史从首个提交开始保留）。

### Builder check 追问四则（2026-12-23 worker 审查提出）与裁定（我可裁定项，用户可否决）
1. **非前缀截断类语法错误（毒化）**：第一个结构性语法错误使流进入 poisoned 状态——状态机冻结在最后合法状态，后续 feed 继续消费字节但不再产生事件；snapshot 返回冻结前的重构值；finish → 新增变体 `Err(InvalidSyntax)`。理由：确定性、单调、可测试；LLM 畸形输出时 UI 保留最后可用画面，harness 得到明确错误。
2. **孤立非法 UTF-8 字节**：就地替换 U+FFFD 后继续（与切块截断的尾字节缓存规则互补；字符串缓冲按字节实现）。
3. **键未闭合或键已闭合但值未开始**：该键值对整体缺失——`{"ke` → `{}`；`{"a":1,"b"` → `{"a":1}`。与既有裁定"未闭合标量值→键值对缺失"同一条规则的两半。
4. **深度超限后**：被忽略容器及其后字节全部**消费并丢弃**（不停留在缓冲，不阻塞 finish 的排空校验）；snapshot = 上限内已建树（超限子树整体缺失）；finish → `Err(DepthLimitExceeded)`（不新增变体）；`Truncated("depth")` 事件在上限触发瞬间发出一次。

## 验收标准（definition of done for v0.1）
1. 上述测试矩阵全绿（proptest ≥10⁶ 案例、fuzz 每目标 ≥10⁸ exec 或 CI 时长上限）
2. 基准曲线证明单遍 O(n)
3. docs.rs 公开 API 100% 文档化 + 3 个 cookbook 示例（tokio 流 / 逐 chunk / snapshot-UI 轮询）
4. crates.io 首版发布（若用户无 token，则降级为"发布就绪"：`cargo publish --dry-run` 通过 + Cargo.toml 元数据齐全）
