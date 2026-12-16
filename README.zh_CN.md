# Qubit Datatype

[![Rust CI](https://github.com/qubit-ltd/rs-datatype/actions/workflows/ci.yml/badge.svg)](https://github.com/qubit-ltd/rs-datatype/actions/workflows/ci.yml)
[![Coverage](https://img.shields.io/endpoint?url=https://qubit-ltd.github.io/rs-datatype/coverage-badge.json)](https://qubit-ltd.github.io/rs-datatype/coverage/)
[![Crates.io](https://img.shields.io/crates/v/qubit-datatype.svg?color=blue)](https://crates.io/crates/qubit-datatype)
[![Rust](https://img.shields.io/badge/rust-1.100.1+-blue.svg?logo=rust)](https://www.rust-lang.org)
[![License](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![English Document](https://img.shields.io/badge/Document-English-blue.svg)](README.md)

`qubit-datatype` 面向需要处理运行时类型值的 Rust 服务，可将配置、协议和数据接入的值转换为
强类型结果。它提供稳定的类型描述、跨数值表示的精确比较和策略化转换，让精度损失、可接受的
文本格式与资源消耗都保持显式可控。逐项 API 请查阅 [docs.rs](https://docs.rs/qubit-datatype)。

## 安装

默认构建不引入可选依赖，提供 `DataType`、`DataTypeOf`、`NumberRef` 和数值比较：

```toml
[dependencies]
qubit-datatype = "0.17.0"
```

启用 `converter` 可进行运行时转换，再按服务需要添加富类型 feature：

```toml
[dependencies]
qubit-datatype = { version = "0.17.0", default-features = false, features = ["converter"] }
```

以上注册表示例适用于对应版本发布之后。

| Feature | 提供的能力 |
| --- | --- |
| `duration` | Duration 单位、带检查的运算、文本编解码、格式化和 Serde 适配器 |
| `converter` | 运行时标量、字符串、Duration、映射和批量转换；包含 `duration` |
| `time`、`big-integer`、`big-decimal`、`url` | 对应富类型的映射；需要转换时与 `converter` 组合启用 |
| `json` | `serde_json::Value` 映射；与 `converter` 组合后可进行 JSON 文本和 `StringMap` 转换 |
| `big-number` | `big-integer` 与 `big-decimal` 的兼容别名 |
| `all` | `converter` 与全部富类型 feature |

富类型 feature 本身不会启用 `converter`。

即使使用默认 feature，`HashMap<String, String>` 也始终通过 `DataTypeOf` 映射到
`StringMap` 描述符，该描述符映射不依赖 `converter`。启用 `converter` 后，可使用内置的同描述符身份转换；组合启用
`converter,json` 后，才提供 String ↔ `StringMap`、`StringMap` → `serde_json::Value`，以及
JSON 文本 → `serde_json::Value` 的路径，也可把 `StringMap` 编码为 JSON 文本。编码器会先按条目数
预检 `max_map_entries_limit()`；若该限额与后续序列化限额都不满足，会优先报告 `MapEntries`。JSON 文本物化为 `Value` 时保留键的原样拼写，重复键保留最后一个值；
`StringMap` 则要求键唯一且值为字符串。泛型 `AdmittedConversion::decode_json::<T>` 仍使用 `T` 自己的
Serde 实现。内置能力矩阵与实际目标入口遵循相同的 feature 路径。

## 快速开始：读取部署配置

假设服务收到 `PORT=8080`、`ADMIN_ENABLED=yes` 和 `RETRY_DELAY=1500ms`，可以明确选择
适合环境变量的策略，再把每个值转换为目标 Rust 类型：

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

结果可直接验证：三个值都成为声明的目标类型，而且 trim、布尔字面量、舍入和 Duration
解释规则都不是隐式选定的。

## 为什么需要它

运行时值经常跨越信任边界和表示边界。临时拼装的解析逻辑可能悄悄舍入数值、接受意外拼写，
或让超大输入消耗无边界的资源。本 crate 将三类问题分开处理：

- `DataType` 与 `DataTypeOf` 为 schema 和元数据提供稳定的类型词汇。
- `NumberRef` 不经由 `f64` 就能比较不同数值表示；排序或构造有序键前要先处理 NaN，因为它没有顺序。验证、存储、确定性排序和键应使用 `Exact`。
- `DataConverter`、`ConversionPolicy` 与 `ConversionLimits` 分别描述转换语义和资源边界；
  只有多次调用必须共享累计操作预算时才需要复用 `ConversionSession`。

## 能力边界

能力矩阵只描述内置目标。会话在分派转换前先准入每个条目。内置适配器对 `Unset` 来源跳过矩阵检查并返回 `Missing`；其他内置目标不支持的组合返回 `DataConversionErrorKind::Unsupported`。自定义 `DataConversionTarget` 可以接受矩阵之外的组合。本 crate 不是通用序列化框架，也不会让任意类型对自动变得可转换。

严格转换是默认行为：保留空白，并拒绝小数转整数截断、数值转浮点舍入、文本转浮点舍入和
不精确的 Duration 输出。只有领域规则确实需要时，才选择 `ConversionPolicy::lossy()` 或
`ConversionPolicy::env_friendly()`。错误会保留稳定分类与类型上下文，但不保存来源值，因此应用
可以报告失败而不会由本 crate 意外暴露环境变量等机密内容。

数值文本语法按目标类型区分：`BigDecimal` 保留其解析器接受的下划线形式，整数目标则会拒绝。
详见[用户手册中的数值文本说明](doc/user_guide.zh_CN.md#profile-与数值文本语法)。

`Date` 使用 `YYYY-MM-DD`，`Time` 使用 `HH:MM:SS[.fraction]`，`PrimitiveDateTime` 要求大写 `T` 且不带偏移。将文本转换为 `time::UtcDateTime` 需要同时启用 `converter` 和 `time`；Instant 输入须带显式 `Z/z` 或 `±HH:MM` 偏移，日期与时间之间接受 `T`、`t` 或单个 ASCII 空格。
秒的小数部分允许 1 至 9 位。所有策略都会拒绝多余位数（包括尾随零）、错误分隔符和闰秒。
UTC 归一化后的年份若超出 `0000` 至 `9999`，会返回 `OutOfRange`，即使启用了
`time/large-dates` 也是如此。

0.16 使用 `time::{Date, Time, PrimitiveDateTime, UtcDateTime}` 替代此前的 `chrono` 时间类型。
输出会裁去小数秒末尾无意义的零，Instant 使用 `+00:00`。从 0.15 迁移时，请检查快照和缓存键。

`DataType::as_str` 返回、Serde 接受并且 `DataType::ALL` 列出的全小写拼写属于兼容性接口。
`isize` 和 `usize` 依赖目标平台的表示，因而被有意排除在外。

## 延伸阅读

完整的配置场景、会话、诊断、Duration 文本和排障请阅读
[English user guide](doc/user_guide.md) 或[中文用户手册](doc/user_guide.zh_CN.md)。
更多设计细节请参阅 [English design note](doc/design.md)、[中文设计说明](doc/design.zh_CN.md)
和 [API 文档](https://docs.rs/qubit-datatype)。
标量字符串转列表的可运行示例涵盖跳过空项、原始错误索引和共享条目预算，详见
[读取部署端口列表](doc/user_guide.zh_CN.md#读取部署端口列表)。运行 Cargo
前，请先使用 `./.infra/bin/prepare-local-path-dependencies.sh` 准备同级的
`../rs-json` 开发依赖（`dev-starfish` 分支），再运行
`cargo run --example deployment_lists --features converter`。

## 测试

运行 Cargo 命令前，请先准备本地路径依赖。这会使用 `dev-starfish`
开发分支检出同级的 `../rs-json` 仓库：

```bash
./.infra/bin/prepare-local-path-dependencies.sh
```

```bash
# 使用默认 feature 集运行测试
cargo test

# 使用项目声明的全部 feature 运行测试
cargo test --all-features

# 运行项目 CI 检查
./.infra/bin/ci-check.sh

# 检查代码覆盖率
./.infra/bin/coverage.sh
```

以上命令用于日常开发和 CI。package 验证属于发布准备，不属于普通 CI 检查。

## 许可证

Copyright (c) 2025 - 2026. Haixing Hu. All rights reserved.

本项目基于 Apache License 2.0 授权。完整许可证文本请参阅
[LICENSE](LICENSE)。

## 贡献

欢迎贡献。请遵循 Rust API 指南，及时更新公共 API 文档与测试，并在提交
Pull Request 前运行 `./.infra/bin/align-ci.sh`格式化代码，运行`./.infra/bin/ci-check.sh`对齐CI要求。

## 作者

**Haixing Hu** - *Qubit Co. Ltd.*

仓库地址：[https://github.com/qubit-ltd/rs-datatype](https://github.com/qubit-ltd/rs-datatype)
