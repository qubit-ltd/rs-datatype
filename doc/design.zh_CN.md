# 转换执行边界

## 问题

`ConversionSession` 持有累计策略和资源记账。把它直接传给每个
`DataConversionTarget` 会让下游目标获得原始操作：它们可以按任意类型对记账、重复准入，
也可能遗漏准入。这些错误可以通过编译，却很难从调用方审计。

## 决策

公开的目标扩展边界改为 `AdmittedConversion<'_, '_, '_>`。目标 trait 的精确签名为
`fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError>`；安全委托方法为
`AdmittedConversion::convert<T>(self) -> Result<T, DataConversionError>`，其中 `T: DataConversionTarget`。
描述符不同时，方法会在调用被委托目标前拒绝。`DataConverter` 只为顶层条目及其输入准入一次，然后创建绑定
运行时来源类型和请求目标类型的 context，包装为 `AdmittedConversion` 后再调用目标。`AdmittedScalarItem` 在消耗一次性 token 后遵循同一规则。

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
StringMap 的结构准入也会先检查根对象，再检查条目。它先按来源顺序事务式遍历；若失败，则按规范顺序回放，
先选取固定八项的字典序前缀，再依次选择容量为 8、16、32 并逐次翻倍的有序窗口，窗口大小不会超过
剩余条目数。这样，前缀中的早期拒绝不会按映射大小分配内存，最后一个条目后也不会再分配空窗口；
较晚的拒绝仍按规范顺序给出确定诊断。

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

内置 String 到 `serde_json::Value` 解码使用专门的 last-wins 对象路径：键按输入字面保留，包括看起来像协议字段的键，重复键保留最后一个值。这不改变泛型 `AdmittedConversion::decode_json::<T>` 的类型化 Serde 反序列化，也不改变 `StringMap` 在物化前拒绝重复键的 visitor。严格 JSON 数值域接受 `i64` 范围内的负整数、`u64` 范围内的非负整数，以及可表示为有限 `f64` 的小数或指数 token。超出范围会产生不含输入值的 `NumberOutOfRange` 诊断，同时保留外层转换错误种类和来源位置。启用 `serde_json/arbitrary_precision` 时，已物化的 `1e400` 等 `Value` 可保持身份转换；文本解码仍拒绝该值，JSON 编码也会拒绝。内置路径返回裸 `Value` 后，调用方执行的递归 clone、drop 等操作不属于转换 session 的记账或栈保证范围。

解码失败时，仅回滚本次解码暂存的结构与载荷；已扣除的顶层条目和来源字节仍保留。解码成功后，结构与载荷费用即已提交，即使自定义目标随后返回错误也不会撤销。

内置 String 到 `Value` 的转换依次检查规范化文本字节数、按根计数的结构预算，再使用专用 last-wins 物化器；该物化器最多打开 127 个容器。结构深度把根标量或容器计为 1。因此，127 个嵌套容器后接末端标量可在深度 128 成功；同一结构深度下若末端为空容器，则会尝试打开第 128 个容器并触发文本解码器的 `Deserialize` 边界。末端为标量的深度 129 会先被默认结构上限 128 拒绝；提高该上限后才会触发文本边界。泛型 `AdmittedConversion::decode_json::<T>` 和已物化 `Value` 路径不受此内置容器限制。下面的标记示例会实际断言这些边界：

<!-- rust-example-test: structured-depth -->
```rust
use qubit_datatype::{
    ConversionLimits, ConversionPolicy, ConversionResource, DataConverter,
    StructuredConversionLimits,
};

fn nested_array_text(depth: usize) -> String {
    format!("{}0{}", "[".repeat(depth - 1), "]".repeat(depth - 1))
}

let policy = ConversionPolicy::strict();
let depth_128 = nested_array_text(128);
assert!(DataConverter::from(depth_128.as_str())
    .to_with::<serde_json::Value>(&policy, &ConversionLimits::default())
    .is_ok());

let depth_129 = nested_array_text(129);
let default_error = DataConverter::from(depth_129.as_str())
    .to_with::<serde_json::Value>(&policy, &ConversionLimits::default())
    .expect_err("默认结构深度上限为 128");
assert_eq!(default_error.resource(), Some(ConversionResource::StructuredDepth));

let extended = ConversionLimits::builder()
    .structured_limits(StructuredConversionLimits::builder().max_depth(150).build())
    .build();
let text_error = DataConverter::from(depth_129.as_str())
    .to_with::<serde_json::Value>(&policy, &extended)
    .expect_err("内置文本容器限额会拒绝深度 129");
assert_eq!(text_error.json_diagnostic().unwrap().category(),
    qubit_datatype::JsonConversionErrorCategory::Deserialize);
let depth_128_empty_container = format!("{}[]{}", "[".repeat(127), "]".repeat(127));
let empty_error = DataConverter::from(depth_128_empty_container.as_str())
    .to_with::<serde_json::Value>(&policy, &extended)
    .expect_err("末端空容器尝试打开第 128 个容器");
assert_eq!(empty_error.json_diagnostic().unwrap().category(),
    qubit_datatype::JsonConversionErrorCategory::Deserialize);

let materialized = (1..129).fold(serde_json::Value::Null, |value, _|
    serde_json::Value::Array(vec![value]));
assert!(DataConverter::from(&materialized)
    .to_with::<serde_json::Value>(&policy, &extended)
    .is_ok());
```

内置 String 到 `serde_json::Value` 的文本路径使用专用 last-wins 物化器：它保留字面键，包括看起来像后端
协议字段的字符串，并保留重复键的最后一个值。这不改变泛型 `AdmittedConversion::decode_json::<T>`，后者仍使用
`T` 的实现进行类型化 Serde 反序列化。String 到 `StringMap` 则使用独立的 `StringMapVisitor`，读取时逐个检查键，
并在物化抹去重复键信息前拒绝重复项。`Value` 接受数组及含非字符串值的对象；`StringMap` 要求对象的键唯一且值为字符串。
形状和重复键错误仍分类为 `InvalidValue`，并带有 `Deserialize` JSON 诊断。

JSON 解码失败时，`DataConversionError::json_diagnostic()` 只保留本 crate 定义的错误类别及可选行列，
不包含输入值、对象键或后端错误文本。位置对应交给解码器的文本（可能已规范化）；`InvalidJson` 和
`NumberOutOfRange` 的列按 Unicode 字符计数，`Deserialize` 的列按 UTF-8 字节计数。缺失的位置保持为 `None`。
`Serialization` 错误和预算错误（`LimitExceeded`）不附带 JSON 诊断；诊断也不改变既有错误相等性或错误来源链。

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

将 `&mut ConversionSession` 改为 `AdmittedConversion` 是在当前发布线之前做出的有意 API 决策。对照已发布的 v0.15.5 原始码与当前候选版本，两个版本的 `DataConversionTarget::convert` 都使用
`fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError>`，而
`AdmittedConversion::convert<T>(self)` 也都执行相同描述符保护。因此这是历史背景，不是 0.15 到 0.16 的新迁移要求。

当前契约是：目标收到已准入来源及绑定的策略、限制、session 和错误上下文；同描述符委托不会重复执行顶层准入或原值结构计费。描述符不匹配时会在调用被委托目标前返回 `Unsupported`。如果 newtype 只是增加领域约束，应沿用被包装类型的描述符，并在委托后检查约束。语义确实不同时，可通过 `source()` 检查和映射，并使用现有预算辅助方法处理输出；不要新建 session 来绕过累计限制。

0.15 到 0.16 的迁移说明另行处理：0.16 用 `time` 类型替代 `chrono` 类型，并调整文本输出，详见[时间文本契约与迁移](#时间文本契约与迁移)。该版本迁移并未引入 `AdmittedConversion` 决策。

## 运行时描述与能力发现

近似比较中的正 scale `BigDecimal` 投影会先保守判断溢出和极小值，再使用正确舍入的十进制解析。这会在舍入边界保留系数位；极小值可能投影为带符号零，溢出则回退到精确比较。负 scale 仍使用有界整数投影。这是近似比较规则，不会放宽严格转换。

`DataType` 自身负责稳定名称和不依赖 feature 的语义分类。调用方直接使用
`DataType::as_str` 和 `DataType::category`。

转换路径拓扑只保留一份内部规范矩阵。公开的 `ConversionCapabilities` 门面先依据当前
`HashMap<String, String>` 即使在默认 feature 下，也始终通过 `DataTypeOf` 映射到 `StringMap` 描述符。
Cargo features 过滤来源和目标的可用性，再查询该矩阵。启用 `converter` 后可使用同类型身份转换；组合启用
`converter,json` 会增加 String ↔ StringMap、StringMap → JSON，以及带条目数预检的 StringMap JSON 文本编码路径。这样既保留公开的 feature 能力发现，又避免文档、能力查询与转换器分派关系各自演化出并行策略表。该矩阵只描述内置目标；自定义 `DataConversionTarget` 可以支持其他组合。会话先准入条目，再分派目标。内置适配器对 `Unset` 来源跳过矩阵检查并返回 `Missing`；其他不受支持的内置组合返回 `Unsupported`。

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
