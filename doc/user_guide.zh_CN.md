# Qubit Datatype 用户手册

[English user guide](user_guide.md) · 适用于 `qubit-datatype` ^0.18

本手册面向需要把配置、协议或数据接入值转换为 Rust 强类型的应用开发者。它说明如何
显式控制精度、可接受的文本格式和资源消耗；项目能力概览请看
[README](../README.zh_CN.md)，逐项 API 请查阅
[docs.rs](https://docs.rs/qubit-datatype)。

## 手册目标与读者

当来源类型只能在运行时确定、需要稳定的类型词汇，或必须在不同数值表示之间比较而不
隐式经过 `f64` 时，可以使用本 crate。它不是通用序列化框架，也不会让不受支持的来源与
目标类型组合自动变得可转换。

默认 feature 提供 `DataType`、`DataTypeOf`、`NumberRef` 和数值比较。启用 `duration`
可使用 Duration 文本与 Serde 适配器；启用 `converter` 可进行运行时转换。`time`、
`big-integer`、`big-decimal`、`url`、`json` 等富类型 feature 会增加相应映射，但只有与
`converter` 一同启用时才参与转换。即使使用默认 feature，`HashMap<String, String>` 也始终由
`DataTypeOf` 映射到 `StringMap` 描述符，该描述符映射不依赖 `converter`；`converter` 提供同描述符身份转换，
`converter,json` 则增加文本解析和格式化路径。JSON 数值 token 遵循严格范围：负整数必须落在 `i64` 范围内，
非负整数必须落在 `u64` 范围内，小数或指数形式必须能表示为有限 `f64`。越界诊断类别为
`NumberOutOfRange`，并保留解码器提供的位置。`InvalidJson` 和 `NumberOutOfRange` 的列按 Unicode 字符计数，
`Deserialize` 的列按 UTF-8 字节计数；JSON `Serialization` 及预算错误不附带诊断。启用 `serde_json/arbitrary_precision` 后，已物化的
`1e400` 等 `Value` 可以保持身份转换，但文本解码和 JSON 编码仍会拒绝。

## 概念模型

`DataType` 是 crate 的稳定运行时类型词汇，`DataTypeOf` 将受支持的 Rust 类型映射到该
词汇。`DataConverter` 持有或借用运行时来源值；一次转换由 `ConversionPolicy` 决定语义，
由 `ConversionLimits` 限制资源。只有多次调用必须共用累计预算时，才需要
`ConversionSession`。

```text
运行时来源值 ── DataConverter ── 策略 + 限制 ──> 强类型结果
                                      │
                                      └─ 可选的共享 ConversionSession
```

`DataConversionError` 提供稳定的错误分类和类型上下文，但刻意不保留来源值。因此，即使
来源是环境变量，也可在不意外泄露内容的情况下报告错误。

## 实战场景：读取部署配置

假设服务收到 `PORT=8080`、`ADMIN_ENABLED=yes` 和 `RETRY_DELAY=1500ms`。成功标准是
得到 `u16`、`bool` 和 `Duration`；不合法值必须以稳定的错误分类被拒绝，不能悄悄转换。

### 安装与最小配置

添加转换和 Duration API：

```toml
[dependencies]
qubit-datatype = { version = "^0.18", default-features = false, features = ["converter"] }
```

`converter` 已包含 `duration`。如果只需要 `DataType` 和 `NumberRef`，使用不带可选
feature 的 `qubit-datatype = "^0.18"` 即可。

### 核心工作流

严格策略是默认值：保留空白，并拒绝会损失精度的数值和 Duration 转换。默认布尔字面量为 `true` 和 `false`，按 ASCII 字母大小写折叠匹配；可独立设置 `case_sensitive`。字面量匹配先于长度检查。未匹配的文本依次检查 `numeric.max_text_bytes`、整数词法和 `BooleanNumericPolicy`（默认为 `ZeroOrOne`）。因此 `+01` 为真、`-0` 为假，而 `2` 返回 `InvalidBoolean`；将策略设为 `BooleanNumericPolicy::Reject` 即可只接受字面量。超长的未匹配文本会先返回 `NumericTextBytes` 限额错误。错误包含类型和资源上下文，不会保留来源值。处理环境变量风格的输入时，通常可明确选用 `env_friendly()`。

<!-- rust-example-test: deployment -->
```rust
use std::time::Duration;

use qubit_datatype::{ConversionLimits, ConversionPolicy, DataConversionError, DataConverter};

fn main() -> Result<(), DataConversionError> {
    let policy = ConversionPolicy::env_friendly();
    let limits = ConversionLimits::default();

    let port = DataConverter::from("8080").to_with::<u16>(&policy, &limits)?;
    let admin = DataConverter::from(" yes ").to_with::<bool>(&policy, &limits)?;
    let retry = DataConverter::from("1500ms").to_with::<Duration>(&policy, &limits)?;

    assert_eq!(port, 8080);
    assert!(admin);
    assert_eq!(retry, Duration::from_millis(1500));
    Ok(())
}
```

执行结果可以直接观察：三个值都已成为目标 Rust 类型，而且没有隐式选择转换规则。各次
调用彼此独立时，使用 `to_with` 即可；该方法每次都会创建新的会话。

### Profile 与数值文本语法

转换 profile 用于选择文本规范化和转换行为，例如是否 trim，或是否允许精度损失；它们不会
让所有目标类型共用同一套数值词法规则。转换器在三种 profile 下会接受以下列出的
`BigDecimal` 下划线形式：`"12_34"`、`"1__2"`、`"12_"` 和 `"1_2.5"`。此处的兼容性
承诺仅限这些形式；直接调用 `BigDecimal` 依赖进行解析时可能接受转换器会拒绝的其他拼写。
固定宽度整数和 `BigInt` 目标会把上述文本视为无效整数语法，并返回 `InvalidSyntax`。

十进制尾数的符号只能作为整个尾数的首字符，例如 `"-.5"` 合法，`".-1"` 会被拒绝。
指数符号则遵循指数语法，因此 `"1e-2"` 和 `"1e+2"` 都合法。严格、宽松和
环境变量友好型 profile 都遵循这些规则；trim 等文本规范化不会把错误位置的
符号变成合法输入。

这种按目标类型区分的行为保留了列出的 `BigDecimal` 解析器兼容形式，同时明确了整数语法。
选择 `lossy()` 或 `env_friendly()` 不会改变各目标解析器接受的数值拼写。

### 为数值转换设置资源上限

`NumericConversionLimits` 的四项限制分别作用于以下转换阶段：

| 限制项 | 生效阶段 |
| --- | --- |
| `max_text_bytes` | 解析数值文本时生效，统计配置的字符串规范化之后的 UTF-8 字节数。 |
| `max_big_integer_digits` | 物化 `BigInt` 结果时生效；前导零和零结果不占用位数额度。 |
| `max_big_decimal_coefficient_digits` | 目标类型为 `BigDecimal` 时生效，包括把已有值复制到该目标。 |
| `max_big_decimal_scale_magnitude` | 目标类型为 `BigDecimal` 时生效，包括把已有值复制到该目标。 |

例如，应用要把整数文本转换为 `BigInt`，需要启用 `converter` 和 `big-integer`，并分别
配置输入文本与结果位数上限：

```toml
[dependencies]
qubit-datatype = { version = "^0.18", default-features = false, features = ["converter", "big-integer"] }
num-bigint = "0.4"
```

下面的完整示例接受三位结果 `999`，并拒绝 `1000`，因为生成的 `BigInt` 有四位。文本上限
高于这两个输入的长度，因此拒绝原因是结果位数超限：

<!-- rust-example-test: big-integer-limits -->
```rust
use num_bigint::BigInt;
use qubit_datatype::{
    ConversionLimits, ConversionPolicy, ConversionResource, DataConverter,
    NumericConversionLimits,
};

fn main() {
    let numeric = NumericConversionLimits::builder()
        .max_text_bytes(64)
        .max_big_integer_digits(3)
        .build();
    let limits = ConversionLimits::builder().numeric_limits(numeric).build();
    let policy = ConversionPolicy::strict();
    assert_eq!(
        DataConverter::from("999").to_with::<BigInt>(&policy, &limits),
        Ok(BigInt::from(999_u16)),
    );
    let error = DataConverter::from("1000")
        .to_with::<BigInt>(&policy, &limits)
        .expect_err("four result digits exceed the configured maximum");
    assert_eq!(error.resource(), Some(ConversionResource::BigIntegerDigits));
    assert_eq!(error.configured_limit(), Some(3));
}
```

这些限制不覆盖已有数值转换过程中的所有临时分配。例如，把已构造的 `BigDecimal` 转为
浮点数时，转换器可能先把完整系数格式化为解析器输入；系数位数和 scale 上限只在目标为
`BigDecimal` 时生效，不会自动限制已有 `BigDecimal` 转整数或浮点数的全部工作量。需要更强的
资源边界时，应在应用的输入或反序列化边界限制不可信数值表示的规模。`NumberRef` 的比较也
独立于转换会话，不受其中的转换预算计量；详见[比较不同数值表示](#比较不同数值表示)。

各 builder 方法的具体约定及生效阶段见
[`NumericConversionLimits` API 文档](https://docs.rs/qubit-datatype/0.18.0/qubit_datatype/struct.NumericConversionLimits.html)。

## 进阶用法

### 读取部署端口列表

对于 `PORTS=8080,, 8443;9000` 这样的标量配置，应显式设置拆分、分隔符、trim 和空项策略。
[可运行的 `deployment_lists` 示例](../examples/deployment_lists.rs)可通过
`cargo run --example deployment_lists --features converter` 执行，下面展示相同的核心调用：

```rust
use qubit_datatype::{
    CollectionConversionPolicy, ConversionLimits, ConversionPolicy,
    DataConversionErrorKind, EmptyItemPolicy, ScalarStringDataConverters,
};

let collection = CollectionConversionPolicy::builder()
    .split_scalar_strings(true)
    .delimiters([',', ';'])
    .trim_items(true)
    .empty_item_policy(EmptyItemPolicy::Skip)
    .build();
let policy = ConversionPolicy::builder().collection_policy(collection).build();
let limits = ConversionLimits::default();
let ports = ScalarStringDataConverters::from("8080,, 8443;9000")
    .to_vec_with::<u16>(&policy, &limits)
    .expect("所有端口都应有效");
assert_eq!(ports, vec![8080, 8443, 9000]);

let error = ScalarStringDataConverters::from("8080,,bad")
    .to_vec_with::<u16>(&policy, &limits)
    .expect_err("第三项无效");
assert_eq!(error.source_index(), 2);
assert_eq!(error.conversion_error().kind(), DataConversionErrorKind::InvalidValue);
assert_eq!(
    ScalarStringDataConverters::from("8080,,bad").to_first_with::<u16>(&policy, &limits)
        .expect("第一项有效"),
    8080,
);
```

`source_index()` 是原始输入中的零起始索引。跳过空项不会重新编号，因此 `bad` 仍是索引 `2`。
`to_first_with` 会在扫描前，先按单来源和累计输入字节上限准入整个原始标量；因此尾部过长时，
整个来源会在扣除任何条目预算前被拒绝。对于 `to_vec_with`，这种整段来源准入失败的索引为 `0`，
且发生在扫描或扣除条目预算之前。开始扫描后，拆分或转换失败会报告原始输入中的零起始条目索引。
准入后，`to_first_with` 会在首个保留项处停止，不检查尚未访问的尾部。若必须确认整个配置有效后才能应用，
请使用 `to_vec_with`。对于已经物化的列表，应改用 `DataConverters`，不需要再次拆分每个字符串元素。

如果多次转换属于同一操作，应复用一个 `ConversionSession`。示例设置两条目的操作上限，
尝试转换三个端口，并在原始索引 `2` 观察到 `ConversionResource::Items`。整个标量来源先准入
并计入字节预算，随后按访问顺序累计条目预算；转换失败不会退还已经扣除的来源字节或条目。
如果后续条目的输出超过上限，成功前缀会被丢弃，但其已提交的输出预算仍然保留；失败子操作暂存的
预算则会回滚。
只有全量转换成功后才应用部署配置；拒绝时可报告索引和错误分类，不要记录可能包含机密的原始配置值。

在更底层的迭代接口中，`ScalarItems` 遇到被拒绝的空项后仍可继续读取，但条目上限错误会耗尽该迭代器。
`AdmittedScalarSource::next_item` 遇到拆分或条目准入错误后会耗尽来源；之后的目标转换错误本身不会耗尽来源。
普通应用可使用 `ScalarStringDataConverters`，由适配器处理这些迭代细节。

### 在一个逻辑操作内共享预算

当整个请求而非单个字段需要共享条目或字节预算时，构造 `ConversionSession`。下面的配置
只允许两个已准入条目，第三次转换会失败。

```rust
use qubit_datatype::{
    ConversionLimits, ConversionOperationLimits, ConversionPolicy,
    ConversionSession, DataConversionError, DataConverter,
};

fn main() -> Result<(), DataConversionError> {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_items(2).build())
        .build();
    let mut session = ConversionSession::new(&policy, &limits);

    assert_eq!(DataConverter::from("1").to_in::<u16>(&mut session)?, 1);
    assert_eq!(DataConverter::from("2").to_in::<u16>(&mut session)?, 2);
    assert!(DataConverter::from("3").to_in::<u16>(&mut session).is_err());
    Ok(())
}
```

条目预算检查通过后，即使后续输入检查或目标转换失败，已扣除的条目额度仍会保留；
已成功扣除的输入字节也不会退回。条目预算检查自身失败时，不会新增条目消耗。
单次输入字节扣减失败时不会新增字节消耗，但不会撤销此前已经扣除的条目额度。
内置 `String` 转换，以及自定义目标通过 `AdmittedConversion::write_string` 进行的渲染，均按 UTF-8 字节计入输出预算。
启用 `json` feature 后，`AdmittedConversion::encode_json` 也会计入实际编码后的 JSON 字节，包括格式字符和转义产生的字节。
每个输出操作仅在自身成功时提交其字节；自定义目标之后失败，不会撤销此前已成功输出操作的计费。
自定义目标自行产生的其他输出不会自动计量，此预算也不限制所有临时分配。其他输入、条目和结构化预算仍遵循原有规则。
需要观察预算时，可使用会话的 `*_used`、`*_remaining` 和 `*_limit` 访问器。`ConversionSession` 是操作级所有者；自定义目标不会直接获得它。

### 安全扩展目标类型

为下游 newtype 实现 `DataConversionTarget`。转换器会传入一个
`AdmittedConversion`，其中包含框架已经选定的原始值，以及绑定好的策略、限制、会话和错误上下文。
这个对象由框架创建，因此目标类型不需要自己实现输入包装，也不能再次执行顶层准入。

```rust
use qubit_datatype::{
    AdmittedConversion, DataConversionError, DataConversionTarget, DataConverter,
    DataType, DataTypeOf,
};

struct Port(u16);

impl DataTypeOf for Port {
    const DATA_TYPE: DataType = DataType::UInt16;
}

impl DataConversionTarget for Port {
    fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        input.convert::<u16>().map(Self)
    }
}

fn main() -> Result<(), DataConversionError> {
    assert_eq!(DataConverter::from("8080").to::<Port>()?.0, 8080);
    Ok(())
}
```

扩展 trait 的精确签名为
`fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError>`。
安全委托方法为 `AdmittedConversion::convert<T>(self) -> Result<T, DataConversionError>`，其中
`T: DataConversionTarget`；它会在运行被委托目标前拒绝描述符不一致。与当前候选版本核对后可确认，
已发布的 v0.15.5 就已有这两个签名和同描述符保护。这是历史决策，不是 0.15 到 0.16 新增的迁移事项。
时间类型相关的版本变化另见[从 0.15 迁移时间类型](#从-015-迁移时间类型)。

`input.convert::<u16>()` 会消费已准入封装，并把同一个来源交给内置目标，不会产生第二次顶层转换。
封装还提供 `from_type()`、`to_type()`、`source()`，以及 JSON 辅助方法（启用 `json` 时）和事务式
`write_string`。旧的不安全委托方法已不再属于 API，原始准入和记账操作仍保持内部可见。

对于物化后的 `Json` 来源转为 `Json`，以及 `StringMap` 来源转为 `Json` 或 `StringMap`，
框架会在调用目标前完成原值结构准入和计费。对应委托目标分别是 `serde_json::Value`（`Json` 或
`StringMap` 来源）和 `HashMap<String, String>`（`StringMap` 来源）。委托同一个来源不会再次执行其
顶层准入或重复扣除原值结构；目标实际执行的工作仍按现有规则记账。例如，`decode_json()` 会在解码过程中
为生成的结构和载荷计费，`encode_json()` 会为编码值及输出计费，而 `account_json_value()` 则在 helper
调用时为传入的物化值计费。显式结构记账只有成功后才提交；解码成功产生的扣减会保留，即使目标随后报错。
结构节点和载荷预算与来源文本字节、顶层条目预算相互独立。

`encode_json()` 仅在编码成功时提交编码结果的结构计费和实际 UTF-8 输出字节。目标随后返回错误，
也不会撤销此前成功的 helper 扣减。排查限额错误时，可分别查看会话中的结构节点、结构载荷和输出字节计数。

委托目标的 `DataType` 必须与这个 context 绑定的外层目标一致。描述符不同，框架会在调用被委托目标前返回 `Unsupported`；错误仍保留原始来源类型和外层目标类型。顶层条目及已成功扣除的输入字节继续计入会话；这次拒绝不会增加其他扣减，也不会退回此前用量。

跨描述符委托会在运行被委托目标前返回 `Unsupported`。如果 newtype 只是给内置类型增加领域约束，应声明与被包装类型相同的 `DataType`，委托转换后再检查领域规则。若语义确实不同，可在自定义目标中通过 `source()` 检查并映射来源值；生成文本或结构化输出时使用现有预算辅助方法。不要另建会话来绕开累计限制。

### 比较不同数值表示

验证、存储、确定性排序和键应选用 `NumericComparisonPolicy::Exact`。排序或构造有序键前必须先拒绝或处理 NaN，因为它没有顺序。`Approximate` 仅适合
成对的 IEEE 风格比较：混合表示时它可能不具备传递性，因此不能用于实现 `Ord`、排序、
分组或构造有序映射和有序集合的键。

```rust
use std::cmp::Ordering;

use qubit_datatype::{NumberRef, NumericComparisonPolicy};

fn main() {
    let integer = NumberRef::from((1_u64 << 53) + 1);
    let float = NumberRef::from((1_u64 << 53) as f64);
    assert_eq!(
        integer.compare(float, NumericComparisonPolicy::Exact),
        Some(Ordering::Greater),
    );
}
```

NaN 没有顺序；正零和负零相等。即使使用 `Exact` 排序，也应先移除或显式处理 NaN。

固定宽度数值的比较不需要堆分配。部分涉及 `BigInt` 或 `BigDecimal` 的路径可能会克隆系数，
或构造精确有理数、十进制数，成本会随数值表示规模增长；某些大数之间也有直接比较路径。
`ConversionLimits` 和 `ConversionSession` 管理的是转换，不会为这种独立比较计量预算。若数值来自
不可信输入，应在输入边界限制其表示规模。

近似比较中的正 scale `BigDecimal` 会在保守判断溢出和极小值后，使用正确舍入的十进制转 binary64 解析。
这会在舍入边界保留系数低位；极小投影可能成为带符号零，溢出则回退到精确比较。负 scale 十进制数继续
使用有界整数投影。该投影只影响近似比较，不改变严格转换。

### 处理接近上限的 Duration 文本输出

`Duration` 转成 `String` 时，会按配置的输出单位舍入。选择
`DurationRoundingPolicy::HalfUp` 后，舍入结果仍须表示不超过 `Duration::MAX` 的值；否则
转换器返回 `OutOfRange`。这项检查不同于 Duration 转整数：后者检查的是目标整数类型能否
表示舍入后的计数。它也不同于 Serde 的 `duration_millis_with_unit` 适配器：适配器在序列化
时会将毫秒计数饱和到上限，而运行时转换会报告范围错误。

```rust
use std::time::Duration;

use qubit_datatype::{
    ConversionLimits, ConversionPolicy, DataConverter, DurationConversionPolicy,
    DurationRoundingPolicy, DurationUnit,
};

fn main() {
    let limits = ConversionLimits::default();
    assert!(DataConverter::from(Duration::MAX)
        .to_with::<String>(&ConversionPolicy::lossy(), &limits)
        .is_err());

    let near_max = Duration::new(u64::MAX, 999_000_000);
    let nanos = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .output_unit(DurationUnit::Nanoseconds)
                .rounding_policy(DurationRoundingPolicy::HalfUp)
                .build(),
        )
        .build();
    let text = DataConverter::from(near_max).to_with::<String>(&nanos, &limits).unwrap();
    assert_eq!(
        DataConverter::from(text.as_str()).to_with::<Duration>(&nanos, &limits),
        Ok(near_max),
    );
}
```

第一项转换使用 `ConversionPolicy::lossy()` 的毫秒输出。`Duration::MAX` 舍入后会超过
Duration 可表示范围，因此返回错误。第二项选择纳秒；这个接近上限的值可以用同一单位输出后再解析回来。

### 单独解析 Duration 文本

不需要运行时转换时，可启用 `duration` 后使用轻量文本 API。默认选项拒绝没有单位后缀的
输入，并要求严格单位拼写。

```rust
use std::time::Duration;

use qubit_datatype::{parse_duration_text, DurationTextOptions};

fn main() -> Result<(), qubit_datatype::DurationParseError> {
    let value = parse_duration_text("1500ms", &DurationTextOptions::default())?;
    assert_eq!(value, Duration::from_millis(1500));
    assert!(parse_duration_text("1500", &DurationTextOptions::default()).is_err());
    Ok(())
}
```

严格模式接受 `us`、`µs` 和 `μs` 三种微秒拼写，但拒绝仅在宽松模式中接受的分钟别名
`m`；规范输出固定使用 `µs` 和 `min`。

Serde 字段应按 wire contract 选择适配器：

| 适配器 | 表示 | 精度与范围 |
| --- | --- | --- |
| `duration_millis` | JSON 数字 | 向毫秒 half-up 舍入；舍入结果超过 `u64::MAX` 毫秒时返回错误 |
| `duration_millis_with_unit` | `"<integer>ms"` | 向毫秒 half-up 舍入；序列化在 `18446744073709551615999ms` 饱和，反序列化则拒绝超出 `Duration` 范围的值 |
| `duration_millis_with_unit_exact` | `"<integer>ms"` | 拒绝亚毫秒值；整毫秒范围遵循 `Duration`，不受 `u64` 毫秒上限约束 |
| `duration_with_unit` | 规范化单位字符串 | 精确，不进行舍入或饱和 |

以下示例只需启用 `duration`，不需要 `converter`。请直接依赖 Serde derive 和
`serde_json`：

```toml
[dependencies]
qubit-datatype = { version = "^0.18", default-features = false, features = ["duration"] }
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
```

<!-- rust-example-test: duration-serde -->
```rust
use std::time::Duration;
use serde::Serialize;

#[derive(Serialize)]
struct NumericDelay {
    #[serde(with = "qubit_datatype::serde::duration_millis")]
    delay: Duration,
}

#[derive(Serialize)]
struct TextDelay {
    #[serde(with = "qubit_datatype::serde::duration_millis_with_unit")]
    delay: Duration,
}

#[derive(Serialize)]
struct ExactDelay {
    #[serde(with = "qubit_datatype::serde::duration_millis_with_unit_exact")]
    delay: Duration,
}

fn main() {
    let rounded = NumericDelay { delay: Duration::from_micros(1_500) };
    assert_eq!(serde_json::to_value(&rounded).unwrap(), serde_json::json!({"delay": 2}));
    let inexact = ExactDelay { delay: Duration::from_micros(1_500) };
    assert!(serde_json::to_string(&inexact).is_err());
    let exact = ExactDelay { delay: Duration::from_millis(2) };
    assert_eq!(serde_json::to_value(&exact).unwrap(), serde_json::json!({"delay": "2ms"}));
    assert!(serde_json::to_string(&NumericDelay { delay: Duration::MAX }).is_err());
    assert_eq!(
        serde_json::to_value(&TextDelay { delay: Duration::MAX }).unwrap(),
        serde_json::json!({"delay": "18446744073709551615999ms"}),
    );
}
```

### 限制结构化输入

读取配置或协议中的嵌套 JSON 时，可用 `StructuredConversionLimits` 在构造目标值前限制
每个值的规模。深度从根值开始计数，根值深度为 1。数组和对象的上限分别按各自的直接
子项统计，不会把整棵树的条目相加。整个会话累计的 `max_structured_nodes` 是另一项预算。

此示例除 `converter` 外还需要启用 `json` feature，并直接依赖 `serde_json`。使用以下依赖配置：

```toml
[dependencies]
qubit-datatype = { version = "^0.18", default-features = false, features = ["converter", "json"] }
serde_json = "1.0"
```

内置 String 到 `Value` 的转换依次检查规范化文本字节数和按根计数的结构预算，再使用专用 last-wins
物化器，最多打开 127 个容器。结构深度把根标量或容器计为 1。因此，127 个容器后接末端标量可在深度
128 成功；同一深度下的末端空容器会尝试打开第 128 个容器并报告 `Deserialize`。默认 `max_depth` 为 128，
末端为标量的深度 129 会先因 `StructuredDepth` 被拒绝；将结构上限调高后才会触发文本解码边界。泛型类型化解码和已物化的 `Value` 不使用这项内置文本限额：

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
```rust
use qubit_datatype::{
    ConversionLimits, ConversionPolicy, ConversionResource, DataConverter,
    StructuredConversionLimits,
};

fn main() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .structured_limits(
            StructuredConversionLimits::builder()
                .max_depth(3)
                .max_sequence_items(2)
                .max_map_entries(1)
                .build(),
        )
        .build();
    let value = DataConverter::from("[[1],[2]]")
        .to_with::<serde_json::Value>(&policy, &limits)
        .expect("嵌套值的深度不超过 3");
    assert_eq!(value, serde_json::json!([[1], [2]]));

    let zero_items = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_sequence_items(0).build())
        .build();
    assert!(DataConverter::from("[]")
        .to_with::<serde_json::Value>(&policy, &zero_items)
        .is_ok());
    let error = DataConverter::from("[1]")
        .to_with::<serde_json::Value>(&policy, &zero_items)
        .expect_err("数组上限为零时应拒绝非空数组");
    assert_eq!(error.resource(), Some(ConversionResource::SequenceItems));
}
```

来源已经是 `serde_json::Value` 时也执行相同检查。深度上限为零时，深度为 1 的根标量也会
被拒绝；数组或对象的子项上限为零时，只有空容器可以通过。

内置 String 到 `Value` 的文本路径先检查规范化文本字节数，再执行按根计数的结构准入，最后在
last-wins 专用物化器最多打开 127 个容器。结构深度把根值计为 1。因此，127 个容器后接末端标量可在深度
128 成功；同一深度下的末端空容器会尝试打开第 128 个容器并报告 `Deserialize`。默认结构限额会先拒绝深度 129；
若将结构上限提高到 150，深度 129 的文本会到达解码器边界，但已物化的深度 129 值仍可通过结构准入。深度 151
则会被 150 的结构限额拒绝。泛型类型化解码和自定义目标的 `AdmittedConversion::decode_json` 使用请求的 Serde 类型，
不受此内置物化器限额影响；自定义 helper 在结构准入后解码传入字节。

内置 JSON 文本到 `serde_json::Value` 使用专用 last-wins 物化器，保留字面键（包括看起来像后端协议字段的名称），
并保留重复键的最后一个值。这与泛型 `AdmittedConversion::decode_json::<T>` 不同，后者仍使用 `T` 的实现进行类型化
Serde 反序列化。String 到 `StringMap` 使用独立的 `StringMapVisitor`，读取对象时逐个检查键，并在物化抹去重复键信息前拒绝重复项。
`Value` 接受数组及含非字符串值的对象；`StringMap` 仅接受键唯一且值为字符串的对象。形状错误和重复键错误均为
`InvalidValue`，并带有 `Deserialize` JSON 诊断。

`max_text_bytes` 限制受支持文本转换路径中的规范化来源文本，不是已物化 JSON 值的单字符串
限额。可复用的 `value()` 模板也携带相同最大值的字符串字节限额，直接应用该模板的使用者会
执行此检查。内置转换会话从模板中选取结构限额，并叠加累计节点和 payload 预算；不会应用模板
的字符串字节限额。因此，该模板不是会话最终生效预算的快照。

自定义目标调用 `AdmittedConversion::decode_json` 时，helper 还会按传入字节的原始长度检查
`max_text_bytes`，其中包括空白。它不会规范化输入，也不会再次准入输入。若此检查拒绝文本，
已扣除的条目和来源字节仍保留扣减，且不会新增结构或输出字节用量。内置文本转 JSON 路径仍会在
解码前检查规范化后的来源文本。

内置 String 到 `serde_json::Value` 的 JSON 文本路径会保留字面键，包括 `"$serde_json::private::Number"`，
重复键保留最后一个值。`StringMap` 则在读取时拒绝重复键，并要求值为字符串。这种特殊物化不改变
`AdmittedConversion::decode_json::<T>`：它仍是使用 `T` 自己 visitor 的类型化 Serde 反序列化。

超出严格 `serde_json::Number` 数值域的 token（包括越界整数或 `1e400`）会产生不包含输入值的
`NumberOutOfRange` 诊断。语法错误仍为 `InvalidJson`；资源错误仍为不带 JSON 诊断的 `LimitExceeded`。
若行列可用则会保留，但不会暴露输入值、键或后端错误文本。`InvalidJson` 和 `NumberOutOfRange` 的列按 Unicode
字符计数，`Deserialize` 的列按 UTF-8 字节计数。JSON `Serialization` 失败和预算错误不附带诊断。

当前值的解码计费采用事务处理：在两节点限额下解码 `[0,1]` 失败会回滚本次暂存节点，因此后续解码仍有额度。
成功解码 `[0]` 会提交两个节点；如果自定义目标随后失败，这些扣减仍保留。两种结果都会保留顶层条目和来源字节扣减。
转换返回裸 `serde_json::Value` 后，调用方递归执行的 clone、drop 等操作不由转换 session 计量，也不受转换栈保证约束。

### 理解策略 builder 的调用顺序

`string_policy` 这样的组 setter 会替换整组策略；`blank_string_policy` 这样的叶 setter 只修改
当前组中的一个字段。设置会按调用顺序生效，因此后调用的组 setter 会重置此前设置的叶字段：

`BooleanConversionPolicy` 的 builder 会收集字面量列表和标量设置，并在 `build()` 时验证最终组合。
因此，先设置 `case_sensitive` 还是先设置字面量不会改变构建结果；同一标量字段重复设置时以后一次
为准。这不改变 `string_policy` 等组 setter 的整组替换行为。

```rust
use qubit_datatype::{
    BlankStringPolicy, CollectionConversionPolicy, ConversionPolicy,
    EmptyItemPolicy, StringConversionPolicy,
};

fn main() {
    let leaf_last = ConversionPolicy::builder()
        .string_policy(StringConversionPolicy::default())
        .blank_string_policy(BlankStringPolicy::Reject)
        .build();
    assert_eq!(leaf_last.string().blank_string_policy(), BlankStringPolicy::Reject);

    let group_last = ConversionPolicy::builder()
        .blank_string_policy(BlankStringPolicy::Reject)
        .string_policy(StringConversionPolicy::default())
        .build();
    assert_eq!(group_last.string().blank_string_policy(), BlankStringPolicy::Preserve);

    let collection = ConversionPolicy::builder()
        .empty_item_policy(EmptyItemPolicy::Reject)
        .collection_policy(CollectionConversionPolicy::default())
        .build();
    assert_eq!(collection.collection().empty_item_policy(), EmptyItemPolicy::Keep);
}
```

### 时间文本形式

| 目标类型 | 接受的文本形式 |
| --- | --- |
| `Date` | `YYYY-MM-DD` |
| `Time` | `HH:MM:SS[.fraction]` |
| `PrimitiveDateTime` | `YYYY-MM-DDTHH:MM:SS[.fraction]`，大写 `T`，不带偏移 |
| `Instant`（`UtcDateTime`） | 日期和时刻之间可用 `T`、`t` 或一个 ASCII 空格，末尾必须带 `Z/z` 或 `±HH:MM` 偏移 |

例如，`2024-06-15 12:30:45Z` 可作为 `Instant` 输入；同样的空格分隔形式不能作为 `PrimitiveDateTime` 输入，后者必须使用大写 `T`。`Date` 和 `PrimitiveDateTime` 的规范字符串输出要求年份位于 `0000..=9999`；Instant 输出为 UTC，并保留 `+00:00`。已构造的时间值转换为同一类型时保持身份语义，不受文本年份限制影响。

### 精确处理 Instant 文本

`time` 会提供时间类型映射；若要把文本转换成这些类型，还需同时启用 `converter`。
`Instant` 接受日期与时钟之间的 `T`、`t` 或单个 ASCII 空格，结尾必须是显式的 `Z/z` 或
`±HH:MM` 偏移。秒的小数部分允许 1 至 9 位。所有策略都会拒绝错误分隔符、闰秒和超精度，
包括尾随零。例如，`.123456789Z` 可以解析，`.1234567890Z` 则会返回稳定的
`InvalidSyntax` 原因。UTC 归一化若跨出 `0000..=9999`，会返回 `OutOfRange`，即使启用了
`time/large-dates` 也是如此。上游数据若带有更高精度，应先按领域规则明确舍入或截断，再进行
转换；也可以直接传入已经构造好的 `UtcDateTime`。

### 从 0.15 迁移时间类型

0.16 将 `chrono` 时间类型换成 `time` 中的 `Date`、`Time`、`PrimitiveDateTime` 和
`UtcDateTime`。请相应更新导入和类型标注。单独启用 `time` 可获得类型映射；启用
`converter,time` 后才可进行文本和运行时转换。

输出格式也会影响可观察结果：小数秒末尾无意义的零会被裁去，Instant 仍保留显式的
`+00:00`。例如，120 毫秒的 `Time` 输出为 `12:30:45.12`，123400 微秒输出为 `.1234`，
纳秒最多保留九位有效精度。若 0.15 输出被用于快照、序列化文本或缓存键，请核对并更新。

## 错误与诊断

应按稳定的 `DataConversionErrorKind` 处理 `DataConversionError`，不要依赖格式化后的错误
文本。主要类别为 `Missing`、`EmptyCollection`、`Unsupported`、`InvalidValue` 和
`LimitExceeded`；`Quantity` 表示原生计量值无法容纳在配置的资源数量中。

```rust
use qubit_datatype::{DataConversionErrorKind, DataConverter};

fn main() {
    let error = DataConverter::from("3.9").to::<i32>().unwrap_err();
    assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
}
```

处理无效值时，如需稳定的拒绝原因，可检查 `reason()`。资源限制失败时，可按需检查
`resource()`、`configured_limit()`、`observed_lower_bound()`、`used()`、`remaining()` 和
`requested()`。批量 API 返回 `DataListConversionError`，其中保留原始 `source_index` 和
转换错误。

当 JSON 解码错误带有诊断元数据时，`json_diagnostic()` 会返回这些安全信息；错误的通用分类仍是
`InvalidValue`。`category()` 返回 `Read`、`EmptyInput`、`InvalidUtf8`、`InvalidJson`、
`UnexpectedTopLevel`、`Deserialize` 或 `NumberOutOfRange`。严格数值范围为负整数 `i64`、
非负整数 `u64`，以及有限 `f64` 小数/指数。诊断不会包含输入值，并会保留可用位置。
启用 `serde_json/arbitrary_precision` 时，已物化的 `1e400` 可保持身份转换，但内置文本解码与 JSON 文本编码仍拒绝该值。下面示例使用 `converter` 和 `json` 两个 feature，并直接依赖
`serde_json`；依赖配置见[限制结构化输入](#限制结构化输入)：

<!-- rust-example-test: json-diagnostics -->
```rust
use qubit_datatype::{DataConverter, JsonConversionErrorCategory};

let error = DataConverter::from("{\n@}")
    .to::<serde_json::Value>()
    .unwrap_err();
let diagnostic = error.json_diagnostic().expect("JSON diagnostic");
assert_eq!(diagnostic.category(), JsonConversionErrorCategory::InvalidJson);
assert_eq!(diagnostic.line(), Some(2));
assert_eq!(diagnostic.column(), Some(1));
```

上面的固定无效 JSON 输入可确定会产生解码错误，因此 `json_diagnostic()` 返回 `Some`。`Some` 表示解码错误带有诊断元数据。
资源限制拒绝属于 `LimitExceeded` 错误，返回 `None`；JSON 序列化失败也返回 `None`。行号从 1 开始。位置对应实际交给解码器的文本；该文本可能已经过规范化。`InvalidJson` 和 `NumberOutOfRange` 的列按
Unicode 字符计数，`Deserialize` 的列按 UTF-8 字节计数。并非每种错误类别或每个调用入口都会提供
行列；解码器未提供的位置由相应访问器返回 `None`。诊断不会保存输入值、对象键或后端错误消息。
预算耗尽仍返回 `LimitExceeded`，且不附带 JSON 诊断。附加诊断不会改变 `DataConversionError` 的
公共相等性比较结果，比较时不考虑诊断。

`requested()` 表示被拒绝的累计请求，可能是保守的最低预留量或格式化器的一次写入量，
而不是最终完整文本的精确长度。资源失败还可通过 `std::error::Error::source` 访问底层原因；
稳定分类仍应优先使用现有访问器。

自定义标量列表适配器应调用 `session.admit_scalar_string_source(text)`，通过返回的
`AdmittedScalarSource::next_item` 逐项借用已准入元素，再用 `convert` 或
`convert_with_session` 消费。该接口保留原始索引，完整来源字节只计费一次；未访问的元素
不会被扫描。分割错误和元素准入错误会终止来源访问。

## 排障

| 现象 | 先检查什么 | 处理方式 |
| --- | --- | --- |
| `Unsupported` | 能力矩阵只覆盖内置目标；检查 feature 与来源/目标组合。会话先准入条目，再分派目标；内置适配器对 `Unset` 跳过矩阵检查并返回 `Missing`。 | 启用 `converter` 和匹配的富类型 feature，选择内置支持的目标，或实现自定义 `DataConversionTarget` 扩展组合。 |
| `" 42 "` 返回 `InvalidValue` | 严格策略不会 trim | 只有确实希望忽略空白时才显式使用 `ConversionPolicy::env_friendly()`。 |
| `"3.9"` 不能转整数 | 严格数值规则会保留精度 | 保持拒绝，或明确选择 `ConversionPolicy::lossy()`。 |
| `LimitExceeded` | 单值限制与会话限制 | 先确认输入可信，再有针对性地提高对应限制。 |
| Duration 文本被拒绝 | 后缀与解析模式 | 使用如 `ms` 的规范后缀；只有外部格式明确时才配置不同策略。 |

## 限制与最佳实践

- 不要把 `DataType` 拼写当作可随意变更的内部文本：`as_str` 返回、Serde 接受且
  `DataType::ALL` 列出的全小写字符串是兼容性接口。
- `isize` 和 `usize` 没有 `DataTypeOf` 映射，因为其表示依赖目标平台。
- 语义策略和资源限制应分开管理：策略决定哪些值可接受，限制约束文本、集合、结构化输入
  和会话。
- 错误保留类型上下文但不保留来源文本。是否记录来源值，应由调用应用自身的机密信息处理
  规则决定。

## 延伸阅读

- [README](../README.zh_CN.md)
- [English user guide](user_guide.md)
- [docs.rs API 文档](https://docs.rs/qubit-datatype)
