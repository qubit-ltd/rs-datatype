# 转换执行边界

## 问题

`ConversionSession` 持有累计策略和资源记账。把它直接传给每个
`DataConversionTarget` 会让下游目标获得原始操作：它们可以按任意类型对记账、重复准入，
也可能遗漏准入。这些错误可以通过编译，却很难从调用方审计。

## 决策

公开的目标扩展边界改为 `AdmittedConversion<'_, '_, '_>`。`DataConverter` 只为顶层条目及其
输入准入一次，然后创建绑定运行时来源类型和请求目标类型的 context，包装为
`AdmittedConversion` 后再调用目标。`AdmittedScalarItem` 在消耗一次性 token 后遵循同一规则。

下游目标收到的是公开封装 `AdmittedConversion`，而不是内部
`ConversionContext`。封装公开 `source()`、`from_type()`、`to_type()`、
`unsupported()`、消费式同描述符 `convert()`，启用 `json` 时的
`decode_json()`、`account_json_value()`、`encode_json()`，以及事务式
`write_string()`。这些操作仍使用框架选定的策略和同一累计会话预算。内部
context 还提供直接访问 `policy()`、`limits()` 和 JSON `decode_json_seed()` 的方法；
下游目标不能调用这些 context 方法。

`ConversionSession` 仍公开构造、复用、标量条目准入、配置和累计用量观察。原始字节和
结构记账原语改为 crate 私有。

标量集合适配器先调用 `admit_scalar_string_source`，为整个输入记账，并返回
`AdmittedScalarSource`。该对象借用 session，并从已记账的原始文本中惰性地产生一次性
`AdmittedScalarItem` token。它保留过滤前的原始来源索引，且不会分配条目字符串。拆分或准入
失败会耗尽该来源；消费者提前结束时，尚未访问的尾部不会被扫描。没有公开入口可以脱离
来源字节记账，单独准入任意替代条目来源。

`StructuredConversionLimits::value()` 是可复用的值限额模板：其中字符串字节限额与
`max_text_bytes` 相同，直接使用模板的消费者会执行该限额。内置转换会话只选取模板的结构限额，
并叠加累计操作预算，不应用该字符串字节限额。`BooleanConversionPolicyBuilder` 会保留尚未验证的
字段，直到 `build()` 时统一验证最终组合，因此构建结果不依赖 setter 顺序。

StringMap 转换为 String 时，会在 JSON 编码收集或排序条目前，先用已知条目数检查
`max_map_entries_limit()`。该长度预检不计费：不会遍历条目，也不会改变累计结构、输入或输出用量。
当条目数限额和其他序列化限额同时拒绝转换时，优先报告 `MapEntries`。预检通过后仍沿用现有事务式
JSON 编码器，保持规范键顺序和原有预算行为。
StringMap 的结构准入也会先检查根对象，再检查条目。它先按来源顺序事务式遍历；若失败，则按规范顺序回放：
先使用固定八项的字典序前缀，再对剩余后缀排序。固定前缀内的拒绝不会按映射大小分配内存；前缀通过后，再排序后缀以确保后续错误诊断确定。

公开的 `AdmittedConversion::decode_json()` helper 会在解码前，按自定义目标实际传入的字节长度
检查 `max_text_bytes`，其中包括空白。它既不规范化，也不会再次准入来源。检查拒绝时，已扣除的
条目和来源字节仍保留扣减，且不会新增结构或输出用量。内置文本转 JSON 路径仍会在解码前检查
规范化后的来源文本。

框架只会对三种描述符组合自动准入物化结构：`Json` 转 `Json`、`StringMap` 转 `StringMap`，以及
`StringMap` 转 `Json`。因此，同描述符委托已准入的 `Json` 不会再次为原结构扣费。自定义目标调用
`decode_json()` 时，解码过程会为生成的节点和载荷计费；调用 `account_json_value()` 时，则为传入的
物化树计费。后续目标报错不会撤销成功操作已经提交的累计用量；显式树记账仅在整个操作成功后提交。
`encode_json()` 在序列化成功时提交编码结构和实际输出字节。顶层条目、来源文本字节、结构节点、结构载荷
与编码输出字节属于不同预算。

内置 String 到 `serde_json::Value` 解码使用专门的 last-wins 对象路径：键按输入字面保留，包括看起来像协议字段的键，重复键保留最后一个值。这不改变泛型 `AdmittedConversion::decode_json::<T>` 的类型化 Serde 反序列化，也不改变 `StringMap` 在物化前拒绝重复键的 visitor。超出严格 `serde_json::Number` 数值域的 JSON 数字 token 会产生不含输入值的 `NumberOutOfRange` 诊断，同时保留外层转换错误种类和来源位置；JSON 编码也遵循相同数值域。内置路径返回裸 `Value` 后，调用方执行的递归 clone、drop 等操作不属于转换 session 的记账或栈保证范围。

解码失败时，仅回滚本次解码暂存的结构与载荷；已扣除的顶层条目和来源字节仍保留。解码成功后，结构与载荷费用即已提交，即使自定义目标随后返回错误也不会撤销。

结构深度准入与文本目标反序列化器的嵌套限制彼此独立。针对锁定的 `serde_json` 依赖，测试中的
嵌套数组和嵌套对象目标形状在根计为 1 的深度 128 作为文本输入时成功；如果结构准入允许继续，
深度 129 会报告反序列化错误。默认 `max_depth` 为 128，因此深度 129 会先报告 `StructuredDepth`。
若要观察文本反序列化器的边界，可先将上限配置为 150：

<!-- rust-example-test: structured-depth -->
```rust
use qubit_datatype::{ConversionLimits, StructuredConversionLimits};

let limits = ConversionLimits::builder()
    .structured_limits(StructuredConversionLimits::builder().max_depth(150).build())
    .build();
assert_eq!(limits.structured().max_depth(), 150);
```

此时深度 129 的已物化值可通过结构准入，文本解码则会报告反序列化错误；深度 151 仍会报告
`StructuredDepth`。这些文本深度数字只是在锁定依赖和测试形状上的观测，不是 `serde_json` 的
通用保证。自定义目标调用 `AdmittedConversion::decode_json()` 时遵循相同的文本反序列化边界。

`structured.rs` 中内置的 `serde_json::Value` 路径将文本物化委托给 `serde_json`，因此重复对象键
遵循后端物化行为，并保留最后一个值。`StringMap` 则使用 `StringMapVisitor` 在读取时逐个检查键并拒绝
重复项；只有在物化丢失重复键信息之前才能完成此检查。`Value` 接受数组及含非字符串值的对象；
`StringMap` 要求对象的键唯一且值为字符串。这些形状和重复键错误仍分类为 `InvalidValue`，并带有
`Deserialize` JSON 诊断。

JSON 解码失败时，`DataConversionError::json_diagnostic()` 只保留本 crate 定义的错误类别及可选行列，
不包含输入值、对象键或后端错误文本。位置对应交给解码器的文本（可能已规范化）；语法错误的列按
Unicode 字符计数，目标反序列化错误的列按 UTF-8 字节计数。缺失的位置保持为 `None`。预算错误仍
保持 `LimitExceeded` 分类且不附带 JSON 诊断；诊断也不改变既有错误相等性或错误来源链。

原始 `ScalarItems` 迭代器在拒绝空条目后仍可继续，并按原始来源索引报告错误；超过保留条目数时只
报错一次，随后耗尽。`AdmittedScalarSource` 则在拆分或条目准入错误（包括拒绝空条目）后耗尽。
已经准入条目后发生的目标转换失败属于后续独立操作。

## 不变量

1. 顶层 converter 调用在目标执行前为条目和输入记账。
2. 委托不会再次进行顶层准入。
3. 每个 context 预算错误都携带当前来源和目标类型。
4. String 渲染或输出准入失败不会提交输出字节。
5. 标量条目 token 只能消耗一次，并且获得已绑定的 context。
6. 每个标量条目 token 都源自已按字节准入的来源，且条目不能超出其对 session 的独占借用。
7. 只有被委托目标的 `DataType` 与 context 绑定的外层目标相同时才允许委托。描述符不同时，
   框架会在调用被委托目标前返回 `Unsupported`；错误保留原始来源类型和外层目标类型。此前已
   扣除的条目与成功扣除的输入用量不回滚，本次拒绝不新增扣减，也不产生输出。
8. 内置目标实现在 trait 直接入口也执行相同的描述符检查，并在消耗准入转换或执行任何转换工作前
   完成检查。因此，直接调用 trait 和普通委托都受此保护。下游自定义实现仍由其实现者负责；框架
   不会隔离任意下游代码。

## 历史 API 决策与当前契约

将 `&mut ConversionSession` 改为 `AdmittedConversion` 是在当前发布线之前做出的有意 API 决策。已发布的
v0.15.5 中，`DataConversionTarget::convert` 签名已经接收 `AdmittedConversion<'_, '_, '_>`，且
`AdmittedConversion::convert` 已执行相同描述符保护。因此，这项历史变更不是 0.15 到 0.16 的新迁移要求。

当前契约是：目标收到已准入来源及绑定的策略、限制、session 和错误上下文；同描述符委托不会重复执行顶层准入或原值结构计费。描述符不匹配时会在调用被委托目标前返回 `Unsupported`。如果 newtype 只是增加领域约束，应沿用被包装类型的描述符，并在委托后检查约束。语义确实不同时，可通过 `source()` 检查和映射，并使用现有预算辅助方法处理输出；不要新建 session 来绕过累计限制。

0.15 到 0.16 的迁移说明另行处理：0.16 用 `time` 类型替代 `chrono` 类型，并调整文本输出，详见[时间文本契约与迁移](#时间文本契约与迁移)。该版本迁移并未引入 `AdmittedConversion` 决策。

## 运行时描述与能力发现

近似比较中的正 scale `BigDecimal` 投影会先保守判断溢出和极小值，再使用正确舍入的十进制解析。这会在舍入边界保留系数位；极小值可能投影为带符号零，溢出则回退到精确比较。负 scale 仍使用有界整数投影。这是近似比较规则，不会放宽严格转换。

`DataType` 自身负责稳定名称和不依赖 feature 的语义分类。调用方直接使用
`DataType::as_str` 和 `DataType::category`。

转换路径拓扑只保留一份内部规范矩阵。公开的 `ConversionCapabilities` 门面先依据当前
Cargo features 过滤来源和目标的可用性，再查询该矩阵。这样既保留公开的 feature 能力发现，又避免文档、能力查询与转换器分派关系各自演化出并行策略表。该矩阵只描述内置目标；自定义 `DataConversionTarget` 可以支持其他组合。会话先准入条目，再分派目标。内置适配器对 `Unset` 来源跳过矩阵检查并返回 `Missing`；其他不受支持的内置组合返回 `Unsupported`。

## 时间文本契约与迁移

| 目标类型 | 文本形式 |
| --- | --- |
| `Date` | `YYYY-MM-DD` |
| `Time` | `HH:MM:SS[.fraction]` |
| `PrimitiveDateTime` | `YYYY-MM-DDTHH:MM:SS[.fraction]`，大写 `T`，不带偏移 |
| Instant（`UtcDateTime`） | 分隔符可为 `T`、`t` 或一个 ASCII 空格，且必须带 `Z/z` 或 `±HH:MM` 偏移 |

同样的空格分隔文本 `2024-06-15 12:30:45`，只有加上明确偏移（例如 `2024-06-15 12:30:45Z`）才可作为 Instant 输入；`PrimitiveDateTime` 必须使用大写 `T`，空格形式会被拒绝。带日期的类型的规范字符串输出要求年份为 `0000..=9999`；已构造值的身份转换保留原值，不受文本格式年份限制。

启用 `converter,time` 后，Instant 文本在日期和时钟之间接受 `T`、`t` 或单个 ASCII 空格；
必须带显式 `Z/z` 或 `±HH:MM` 偏移，小数秒允许 1 至 9 位。解析器先检查固定位置的 ASCII
字段，再交由 `time` 校验日历日期和偏移。错误分隔符、超精度（包括尾随零）及闰秒映射为
`InvalidSyntax`。UTC 归一化失败或归一化后的年份超出 `0..=9999` 时映射为 `OutOfRange`，
不受 `time/large-dates` 影响。解析器之前仍执行来源规范化和会话准入；拒绝时保留此前准入的
条目与输入用量，不增加输出。

0.16 使用 `time::{Date, Time, PrimitiveDateTime, UtcDateTime}` 替代此前的 `chrono` 时间类型。
`time` feature 提供类型映射，`converter,time` 提供转换。格式化会裁去无意义的小数尾零，
Instant 仍保留 `+00:00`。从 0.15 迁移时，请检查输出快照和缓存键。已构造的 Instant 身份
转换以及现有 `UtcDateTime` 输出形式保持不变。
