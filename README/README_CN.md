# layeredcfg

<p align="right">
    <a href="../README.md">English</a> | <strong>中文</strong>
</p>

[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](https://opensource.org/licenses/Apache-2.0)
[![Release](https://img.shields.io/github/v/release/lutianyu2001/layeredcfg)](https://github.com/lutianyu2001/layeredcfg/releases/latest)
[![Crates.io Version](https://img.shields.io/crates/v/layeredcfg)](https://crates.io/crates/layeredcfg)
[![PyPI Version](https://img.shields.io/pypi/v/layeredcfg)](https://pypi.org/project/layeredcfg/)<br>
[![CI](https://github.com/lutianyu2001/layeredcfg/actions/workflows/ci.yml/badge.svg)](https://github.com/lutianyu2001/layeredcfg/actions/workflows/ci.yml)
[![audit](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Faudit.json)](../SECURITY.md#ci)
[![pins](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Fpins.json)](../xtask/src/pins.rs)

一个轻量的分层配置库，核心是 Rust，带 Python 绑定：每个配置项的值取自 TOML 默认值文件、用户的 TOML 文件、环境变量写法的文件、环境变量或命令行，并转换成默认值的类型。

## 目录

- [概述](#概述)
- [功能特性](#功能特性)
- [安全审计](#安全审计)
- [前置要求](#前置要求)
- [安装](#安装)
- [用法](#用法)
- [各层的写法](#各层的写法)
- [用户的 TOML 文件](#用户的-toml-文件)
- [环境变量写法的文件](#环境变量写法的文件)
- [从 pass 读密钥](#从-pass-读密钥)
- [关掉某一层](#关掉某一层)
- [测试](#测试)
- [兼容性](#兼容性)
- [许可证](#许可证)
- [作者](#作者)

## 概述

一个 TOML 默认值文件说明有哪些配置项，每一项是什么类型：就是它默认值的类型。一个配置项的值取自有它的最高一层，

```text
defaults (the TOML file)  <  the user's TOML files  <  env-style files  <  the environment  <  overrides (the command line)
```

并转换成默认值的类型。转换不了就是错，绝不猜：布尔值写成 `ture` 是写错了，不是假。用户的 TOML 文件用的是默认值文件里的键。配置项在环境变量和环境变量写法的文件里的名字是前缀加上键名，大写、点换成下划线：前缀是 `APP_` 时，`server.port` 是 `APP_SERVER_PORT`。文字类型的配置项的值可以引用 pass（标准的 Unix 密码管理器）里的条目，不必写出密钥本身。程序用不到的层可以关掉。

## 功能特性

- 不用在代码里另写一份定义：加一个配置项，就是在 TOML 文件里加一行，带上注释
- 五层：默认值、用户的 TOML 文件、环境变量写法的文件、环境变量、覆盖；除了第一层和最后一层都可以关掉
- 严格转换成默认值的类型，文字照 Python 的方式转换
- 环境变量写法的文件大体照 python-dotenv 的方式读
- 把值原地写回文件，别的字节原样保留（`persist`）
- 密钥显示时打码；可以规定某些配置项只能由文件设置
- 密钥在用到时才从 pass 读，程序的用户能写的每一层都可以引用，整个值写成 `APP_NOTIFY_TOKEN=ref+pass://app/ntfy-token`，或者嵌在值里，例如 `postgres://app:{ref+pass://db/app}@db.local/app`
- Rust 库，自己的 unsafe 代码只有在密码数据库里查家目录这一处；加上没有 unsafe 的 Python 绑定，出错时是 Python 惯用的异常

## 安全审计

[![review](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Freview.json)](../audit/review)
[![deny](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Fdeny.json)](https://github.com/lutianyu2001/layeredcfg/actions/workflows/advisories.yml)
[![vet](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Fvet.json)](../audit/vet)
[![geiger](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Fgeiger.json)](../audit/geiger)
[![miri](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Fmiri.json)](../audit/miri)
[![asan](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Fasan.json)](../audit/asan)
[![coverage](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Fcoverage.json)](../audit/coverage)
[![kani](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Fkani.json)](../audit/kani)
[![fuzz](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Flutianyu2001%2Flayeredcfg%2Fbadges%2Ffuzz.json)](../audit/fuzz)

这是项目维护者自己对代码做的安全审计，不是第三方的审计：它说明查了什么、怎么查的，不保证没有问题。每项检查最近一次的结果和代码一起提交在 [`audit/`](../audit)，记着是在哪个提交上跑的；上面的徽章显示每项结果对 `main` 上现在的代码是否仍然有效。耗时开跑前就能知道的检查（评审记录、deny、vet、geiger、AddressSanitizer、覆盖率和模糊测试），以及只要几分钟的 Miri，在每次发版时由 GitHub 重跑；Kani 手动跑。怎么跑、每项覆盖什么，见 [SECURITY.md](../SECURITY.md)；依赖见 [SUPPLY_CHAIN.md](../SUPPLY_CHAIN.md)。

- **按威胁模型审查。** 每一层里的文字，任何字节都算；密钥会不会出现在显示的值、错误信息和 Python 的异常里，从 pass 读的值也在内；对 pass 的引用（哪些文字算引用，pass 给出的值不会被当作引用再读一遍）；运行 pass 时的参数、输入，以及它一直不结束的情况；`persist` 写的文件同一台机器上的其他用户能不能碰到（权限、符号链接、写了一半的文件），几个进程同时写；`${NAME}` 能不能把一个小文件的值撑得很大。发现的问题都修了，没修的写明留下了什么风险，见 SECURITY.md。
- **`unsafe` 代码。** 绑定层没有（`#![forbid(unsafe_code)]`）。库只在 `src/sys/unix/passwd.rs` 这一个模块里有：为 `~` 和 `~name` 在密码数据库里查家目录（C 库的 `getpwuid_r` 和 `getpwnam_r`，Rust 标准库没有按名字查的函数）。每个 unsafe 块只做一次调用或读一个指针，并写明为什么成立。调用、读取调用填好的结果（有写明的前提条件）和重试三部分分开：重试是安全代码，C 库可能给的每种回答都有测试，Kani 对任意回答序列都证明过；读取在 Miri 下用照 C 库的方式造出的结果测试；真实的调用在 glibc、musl 和 macOS 上和 `getent`（Linux）、`dscl`（macOS）对照，并在 AddressSanitizer 下跑。这个模块有两位评审读过，评审记录带着文件的哈希，文件一改就要重新评审（`cargo xtask review`）。依赖里的 `unsafe` 由 cargo geiger 计数，大部分在调用 Python C API 的 PyO3 里。
- **依赖。** 25 个 crate，只来自 crates.io，由 cargo deny 检查已知漏洞、无人维护或被撤回的 crate、许可证和来源。cargo vet 里，2 个有其他组织的审计记录（导入的），其余 23 个由维护者自己批准（certify），没有豁免。依赖没有本地化（vendor）：这是一个库，`Cargo.lock` 固定了每个版本和校验和。
- **Miri。** Rust 库里不启动程序的 71 个测试（各层、persist、环境变量写法的文件、读文字的函数、对 pass 的引用）在 Miri 下跑过，没有未定义行为。运行程序（代替 pass 的程序或 shell）的 8 个测试 Miri 跑不了，不在其内；绑定层调用 Python 的 C API，也不在其内。
- **模糊测试。** 三个 target，在工作站上每个跑一小时，发版时每个跑四小时：`envfile`（读出的语句按顺序落在原文以内，`persist` 写进去的值读回来不变）、`numbers`（整数和浮点数写出来再读回来不变，ASCII 以外的数字也算，`strip` 幂等，列表的每项不含逗号、首尾没有空白）、`config`（读默认值，以及对每个配置项 `get`、`shown`、`references`、`path`、`set` 都不 panic，引用 pass 的值也在内，它们都被打码，也从不让 pass 运行；读出的引用按原样写回去就是读之前的文字，转义也算在内）。
- **Kani。** 14 个证明：在 6 字节以内的任何输入下，不论 ASCII 以外的字符被当作什么，UTF-8 的解码和标准库一致，空白只在字符之间切，整数和布尔值读取不 panic、不溢出，列表只在逗号处切开；在 6 字节以内的任何 ASCII 输入下，空白一次去干净，整数读取结果和 `str::parse` 一致；另外 21 字节的整数在 64 位边界处读得准确；对任意回答序列，查密码数据库的重试都照规矩做，并在限制以内结束。每个证明单独跑、事先编译好，2026-12-20 在 11f4907 上跑，机器是 AMD Ryzen 9 5950X、32 GB 内存：

  | 证明 | 耗时 | 峰值内存 |
  |---|---|---|
  | `decode_past_the_end_is_no_character` | 2 秒 | 95 MiB |
  | `decode_reads_utf8_as_the_standard_library_does` | 47 秒 | 1.3 GiB |
  | `parse_bool_does_not_panic` | 16 秒 | 653 MiB |
  | `parse_int_does_not_panic_or_overflow` | 35 秒 | 1.4 GiB |
  | `parse_int_is_exact_at_the_largest_i64` | 15 分 49 秒 | 9.6 GiB |
  | `parse_int_is_exact_at_the_smallest_i64` | 13 分 54 秒 | 9.6 GiB |
  | `parse_int_is_exact_past_u64` | 13 分 51 秒 | 9.6 GiB |
  | `parse_int_is_exact_past_u64_negative` | 13 分 51 秒 | 9.6 GiB |
  | `parse_int_reads_plain_numbers_as_the_standard_library_does` | 1 分 7 秒 | 2.2 GiB |
  | `space_at_stays_in_the_text` | 1 秒 | 107 MiB |
  | `split_list_cuts_at_the_commas_and_nowhere_else` | 51 秒 | 2.1 GiB |
  | `strip_str_cuts_at_the_boundaries_of_characters` | 23 秒 | 1.1 GiB |
  | `strip_takes_whitespace_off_once_and_for_all` | 19 秒 | 1009 MiB |
  | `the_password_lookup_retries_end_within_their_limits` | 15 秒 | 819 MiB |
- **分支覆盖率。** Rust 测试走到了 Rust 代码 430 个分支中的 87.91%，其中库的 408 个里是 92.65%（`audit/coverage/summary.txt`）；绑定层的 22 个留给 Python 测试。
- **两路评审。** 每次改动都经过代码评审；最敏感的代码（环境变量写法的文件的读取器、`persist`、密钥打码）另由几位评审从头到尾读过，给他们的只有威胁模型，没有已有的结论；运行 pass 的代码由一位评审从头到尾读过。

这些说明了什么：本项目自己的代码是 Rust，`unsafe` 只有调用密码数据库的那两处，没有内存错误（除非编译器、C 库或依赖里的 `unsafe` 代码有错），上面的检查也没有发现 panic、溢出或未定义行为。没有说明什么：Rust 不排除逻辑错误；依赖里的 `unsafe` 代码靠它们自己和它们的审计记录；Miri 和 Kani 都跟不进对 C 库的调用，那部分只靠测试；Kani 只证明界限以内的输入，模糊测试只是抽样。没有证明、只靠测试和模糊测试覆盖的：ASCII 以外哪些字符算空白或数字（取自正在运行的 Python，Python 测试对它的每个数字和空白字符逐一对照过）、`parse_float`、环境变量写法的文件的读取器、对 pass 的引用的读取，以及读文字的函数之上的部分（各层、`persist`）。

## 前置要求

- Python 包要求 Python 3.10 或更新，crate 要求 Rust 1.88 或更新
- 从源码构建和跑测试时：
  - [rustup](https://rustup.rs)：第一次用到时会装上 `rust-toolchain.toml` 固定的 Rust 版本（1.99.1）
  - [pixi](https://pixi.sh)，其余的都由它装进这个目录的环境：
    - [maturin](https://www.maturin.rs) ≥1.9
    - Python 3.12：给绑定层和它的测试用

## 安装

### 从 PyPI 安装（推荐）

```bash
pip install layeredcfg
```

wheel 只有 Linux 的（x86_64 和 aarch64，glibc 和 musl），每个平台一个，适用于 Python 3.10 及以后的所有版本。其他系统（macOS、Windows）上 pip 会从源码包构建，需要 Rust 1.88 或更新。

### 从 crates.io 安装

```bash
cargo add layeredcfg
```

### 从源码构建

1. 克隆仓库：

   ```bash
   git clone https://github.com/lutianyu2001/layeredcfg.git
   cd layeredcfg
   ```

2. 打出 wheel，放在 `dist/`：

   ```bash
   pixi run wheel
   ```

3. 装进你的 Python：

   ```bash
   pip install dist/layeredcfg-*.whl
   ```

Rust 项目不从 crates.io 而从这个仓库取 crate 时，按路径或这个仓库的 git 地址依赖 `crates/layeredcfg` 即可。

发布到 PyPI 的文件（源码包和各平台的 wheel）用 `pixi run release-files <tag>` 从发布的 tag 构建，放在 `dist/`。它需要 [zig](https://ziglang.org)、各个 wheel 的 Rust target（`rustup target add`）和 [cargo-about](https://github.com/EmbarkStudios/cargo-about) 0.9.3，后者把编进 wheel 的 crate 的协议全文收集进每个 wheel。构建出的文件里只要出现构建它的机器上的路径，或者缺了这些协议全文，它就失败。

## 用法

### Python

```python
from pathlib import Path

from layeredcfg import Config, find_upward

config = Config(
    "defaults.toml",
    prefix="APP_",
    user_files=["/etc/app/config.toml", Path.home() / ".config/app/config.toml"],  # a later file wins
    files=[find_upward(".env.local"), "/srv/app/.env.local"],  # a later file wins
    root="/srv/app",                    # what a relative path is relative to
    file_only={"log.max_dir_size_mib"}, # not to be overridden on the command line
    persisted={"subagent.timeout_minutes"},
    secret={"notify.token"},
    disabled=set(),                     # layers turned off: "user", "file", "env"
    pass_references=True,               # False: ref+pass:// is text like any other
)

config.server.port                   # 8420, an int, as the default is
config.get("server.port")
config.set("server.port", "8421")    # an override, converted at once
config.path("data.dir")              # ~ expanded, a relative path joined to the root
config.source("server.port")         # "override", "env", "file", "user" or "default"
config.shown("notify.token")         # "***" when it has a value
config.references("notify.token")    # ["app/ntfy-token"]: its references to pass, as written after ref+pass://
config.problems()                    # every value of the environment and the files that does not convert
config.persist("subagent.timeout_minutes", 45)  # written into the file for good, in force at once
```

出错时是 Python 惯用的异常：`UnknownKey` 是 `KeyError`，`InvalidValue` 和 `FileOnlyKey` 是 `ValueError`，`NotPersisted` 是 `KeyError`，`BadUserFile` 是 `ValueError`，`PassError` 表示值引用了 pass 却读不出来，它们都是 `ConfigError`；不存在的属性是 `AttributeError`。错误信息是模板，程序可以换成自己的话（`messages=`，见 `layeredcfg.MESSAGES`）。

环境变量就是 `os.environ`（或者 `environ=` 给的映射），取值时才读：Python 代码设的变量立即生效。文件里的值只读进配置，绝不放进进程的环境变量：那样的话，这个进程启动的每个程序都会继承它们。`persist` 也不改环境变量（见[环境变量写法的文件](#环境变量写法的文件)）。

### Rust

```rust,no_run
use layeredcfg::{Config, Options, Source, Value};

fn main() -> Result<(), layeredcfg::Error> {
    let options = Options {
        prefix: "APP_".to_owned(),
        user_files: vec!["/etc/app/config.toml".into()],
        files: vec!["/srv/app/.env.local".into()],
        disabled: [Source::Env].into(), // the environment's variables are no settings here
        ..Options::default()
    };
    let mut config = Config::load("defaults.toml", options)?;
    let Value::Int(port) = config.get("server.port")? else { unreachable!() };
    config.set("server.port", "8421")?;
    println!("{port}");
    Ok(())
}
```

值是 `layeredcfg::Value`（`Bool`、`Int`、`Float`、`Str`、`List`）；调用方给的值是 `Raw`，文字（`&str`、`String`、`OsString`）、其他类型和 `Value` 都能转成它。环境变量和文件里的文字是 `OsString`，不一定是 UTF-8。出错时返回 `layeredcfg::Error`，`kind()` 说明是哪种错。环境变量默认是进程的，`Options::environment` 可以换成别的（`Environment::new`），而且只读不写。TOML 用 [toml](https://crates.io/crates/toml) crate 读。

## 各层的写法

| 默认值的类型 | 写成文字时 |
|---|---|
| 布尔 | `1`、`true`、`yes`、`on`；`0`、`false`、`no`、`off` 或空（不分大小写） |
| 整数 | 和 Python 的 `int()` 一样：首尾空白、正负号、数字、数字之间的下划线 |
| 浮点数 | 和 Python 的 `float()` 一样：同上，再加小数点、指数、`inf`、`nan` |
| 字符串 | 原样 |
| 字符串列表 | 逗号分隔，每项去掉首尾空白，空项不要 |

文字必须是 UTF-8（不是的算写错）。数字和空白照 Python 认，ASCII 以外的也认：`８４２０` 和 `int()` 读出来一样是 8420，不换行空格、全角空格（U+3000）都算空白，值里和文件里都是。ASCII 以外的字符，绑定层去问正在运行的 Python（`str.isspace()`、`unicodedata.decimal()`），所以每个平台只有一个 wheel，读文字时用的是运行它的那个 Python 的 Unicode 版本。在 Rust 里，ASCII 以外的空白照 Unicode 认（`char::is_whitespace`，字符和 Python 的一样），ASCII 以外没有数字，和 `str::parse` 一样，除非用 `text::set_beyond_ascii` 另行指定。从 Python 给的不是文字的值，照 Python 的转换（`int()`、`float()`、`bool()`、`str()`、`list()`），`Decimal`、`None` 也一样。别的类型的 TOML 默认值（日期、数字的列表）在读文件时就拒绝：别的层写不出这种值。浮点数写回去的样子和 Python 一样（`45.0`、`1e+16`），所以换成这个库以后，Python 程序的行为不变。

## 用户的 TOML 文件

默认值是程序的；用户把要改的配置项写进同样键名的 TOML 文件，不改的可以不写：

```toml
[server]
port = 9000
```

文件不存在就跳过，后面的文件比前面的优先（先是系统的文件，再是用户自己的）。值照别的层转换文字的方式转换成默认值的类型（整数写成 `"9000"` 是 9000，布尔值写成 `"no"` 是假）。生成配置和调用 `reload_files` 时读这些文件，文件里写错了当时就报错，报 `BadUserFile`，错误信息里有文件、行和列：TOML 语法错误、不是配置项的键或表、转换不了的值（密钥的值显示成 `***`）。调用方自己读到的文字用 `set_user_text` 给；读到了什么用 `user_values` 看。

## 环境变量写法的文件

一行一个 `NAME=value`，大体和 python-dotenv 一样：注释、`export `、不加引号的值（空白后面的 `#` 开始注释，所以 `NAME= # 备注` 是空的）、`'单引号'` 里原样、`"双引号"` 里有转义、引号里可以跨行，不加引号和双引号的值里可以写 `${NAME}` 或 `${NAME:-默认}`（先找这个文件前面写过的，再找环境变量；单引号里原样不动，python-dotenv 会展开）。开头的 BOM、`\r\n` 和 `\r` 结尾的行也认。这里的空白也照 Python 认，和 python-dotenv 的 `\s` 一样：`#` 前面是全角空格，也和普通空格一样开始注释。

名字不要加引号。`'NAME'=value` 这种给名字加引号的写法不规范，这个库不支持，也不打算支持（python-dotenv 会把它读成 `NAME`）：在这里引号算名字的一部分，对不上任何配置项，这一行不起作用，也不会报错。

`persist` 换掉这个配置项的那条赋值（前面可以有 `export `，引号里跨行的值整个换掉），删掉后面同名的，别的字节原样保留，然后一次把文件换上去：权限照原文件（新文件是 0600），从写的那一刻起就是；符号链接留着，写的是它指向的文件。几个进程同时写不会把文件写坏，但留下的是最后一个写的。配置读到的值跟着变，除非排在这个文件后面的文件也设了同一个名字。环境变量里有这个变量时（它比文件优先），只要环境变量还是 `persist` 写入时的那个值，配置就改用写进去的值（把它设成别的值，读到的就是那个值）；环境变量本身不改，所以进程里别的代码和它启动的程序看到的还是原来的值。文件里有没闭合的引号时，读的时候会跳过它那一行；要写的值里如果正好有这种引号，它会让那个引号闭合，把中间的行都吞进去，所以这时 `persist` 报错，不动文件。

## 从 pass 读密钥

文字类型的配置项的值可以引用 [pass](https://www.passwordstore.org)（标准的 Unix 密码管理器）里的条目，这样密钥本身不出现在任何文件和变量里。引用有两种写法：

- **整个值**写成 `ref+pass://<条目>`，值就是这个条目的值。
- **嵌在值里**写成 `{ref+pass://<条目>}`，可以写好几处，每处换成它的条目的值。引用到第一个 `}` 为止。

引用取的是条目的第一行，加上片段可以取别的行。`ref+pass://<条目>#<n>` 取第 n 行（从 1 数起）；`ref+pass://<条目>#<字段>` 取第一行之后第一个形如 `<字段>: <值>` 的行的值（pass 用这种写法存用户名、网址等），字段名要完全一致，冒号后面的空格和制表符去掉。全是数字的片段一律当行号。嵌在值里也一样写（`{ref+pass://db/app#username}`）。片段从最后一个 `#` 处分开，所以条目名里有 `#` 时要明确写出片段（`a#b#1`）。

两种写法不加引号也能原样穿过 shell（bash 和 fish 都不展开它们）；整个值的写法不带花括号，所以 YAML 也把它当普通文字读。环境变量里这样写：

```sh
APP_NOTIFY_TOKEN=ref+pass://app/ntfy-token my-program
```

环境变量写法的文件里这样写，文件自己的引号和 `${NAME}` 处理完以后才看是不是引用：

```sh
APP_NOTIFY_TOKEN=ref+pass://app/ntfy-token
APP_DATABASE_URL=postgres://app:{ref+pass://db/app}@db.local/app
```

用户的 TOML 文件里这样写：

```toml
[notify]
token = "ref+pass://app/ntfy-token"
```

覆盖这一层也可以写（`config.set("notify.token", "ref+pass://app/other")`）。默认值不接受引用，默认值里有引用时，读默认值就会报错。只有文字类型的配置项的值才当引用读；别的类型（整数、列表）里同样的文字只是普通的值，转换不了就是转换错误。

`{{ref+pass://` 表示文字 `{ref+pass://`，每一层都一样。整个值的写法没有这种转义，文字类型的配置项的值只要以 `ref+pass://` 开头，就一定是引用。

条目的内容是 `pass show <条目>` 的全部输出，必须整个是 UTF-8；取出的行不含行尾（`\n` 或 `\r\n`），也不会被当作引用再读一遍。第一次要用到它的值时（`get`、属性、`path`）才读这个条目，生成配置时不读，而且只读一次；读到的全部输出在配置的整个生命期里都留着，不管取哪一行，引用这个条目的地方都用它，`reload_files` 会把它清掉。运行 pass 时标准输入是关闭的，输出被截获，条目名作为一个参数传过去，从不经过 shell；30 秒内没结束就杀掉。`pass_program=` 和 `pass_timeout=`（`Options::pass_program`、`Options::pass_timeout`）可以换掉程序（在 `PATH` 上找）和时限，比如换成命令行相同的另一个密码库 `gopass`。pass 拿到的是进程的环境变量（`PASSWORD_STORE_DIR`、GPG agent），不是 `environ=` 给的映射。

引用了 pass 的值不管配置项在不在 `secret` 里都算密钥。`shown` 直接给出 `***`，不运行 pass，错误信息里也从不出现这个值。`source` 给出写着引用的那一层，`references` 给出引用的条目，都不运行 pass。`persist` 按给它的样子写入带引用的值，从不写入 pass 给出的值，所以写成引用的配置项写完还是引用。

会拒绝或报告的情况有这些：

- **引用写错了。** 没有 `}` 闭合的 `{ref+pass://`，不能交给 pass 的条目名（空的、以 `-` 开头的、含 NUL 或换行的），或者既不是行号也不是字段的片段（空的、`0`、以 `0` 开头的数字、太大的数字），绝不当普通文字处理。环境变量和文件里的由 `problems()` 列出，`set` 和 `persist` 拒绝，用户的 TOML 文件里有它就报 `BadUserFile`，`get` 抛出 `PassError`，这些都不运行 pass。
- **pass 出错。** `get` 抛出 `PassError`（`ErrorKind::Pass`），信息里有配置项、条目名和原因。原因有这几种，即程序启动不了，退出码不是 0（附上它写到标准错误的内容，其中的控制字符换成空格）或者被信号终止，超时，输出不是 UTF-8，条目里没有要取的那一行或那个字段（信息里写出行号或字段名，但不写条目里的任何内容）（`PassError.failure`、`Error::pass_failure`）。一个值里的引用全部检查过以后才运行 pass。出错的结果不留着，下次 `get` 会重新运行 pass。

条目名不当作密钥，错误信息和 `references` 会完整给出。在 Python 里，pass 运行期间其他线程要等着。

引用开着时，能给文字类型的配置项写值的人，就能读到进程能读的任何条目。能写值的不只是环境变量和文件，还有程序交给 `set` 或 `persist` 的任何文字。程序如果要保存不那么可信的人输入的内容（比如设置页面里保存一个网址），就用 `pass_references=False`（`Options::pass_references`）关掉引用，或者先检查这些值。关掉以后，`ref+pass://` 和 `{ref+pass://` 就是普通文字，值和写的一模一样，不检查、不打码、不拒绝、不报告，也从不运行 pass。

## 关掉某一层

`disabled`（Rust 里是 `Options::disabled`）列出程序用不到的层：`user`、`file`、`env`（`Source::User`、`Source::File`、`Source::Env`）。关掉的层一个值都不读，它们里面写错的值也不算问题。不是配置项的东西照样读环境变量：路径里的 `~` 用 `HOME`（Windows 上是 `USERPROFILE`），环境变量写法的文件里的 `${NAME}` 也照样展开。`persist` 写的是环境变量写法的文件，这一层关掉时它报错。默认值和覆盖这两层不能关；不要覆盖的程序不调用 `set` 就行。

## 测试

| 命令 | 说明 |
|---|---|
| `pixi run test` | Rust 和 Python 的测试 |
| `pixi run test-rust` | Rust 的测试 |
| `pixi run test-python` | 打出并安装 wheel，再跑 Python 的测试 |
| `pixi run lint` | rustfmt 和 clippy |

## 兼容性

兼容 Linux、macOS 和 Windows。

测试环境：

- Ubuntu 24.04.4 LTS（x86_64）
  - Rust 1.99.1
  - Python 3.12.15，manylinux 的 wheel 另在 Python 3.15.0 上测过
  - [maturin](https://github.com/PyO3/maturin) 1.15.0
  - [PyO3](https://github.com/PyO3/pyo3) 0.30.1
  - [toml](https://crates.io/crates/toml) 1.1.8
- Windows 10 22H2（10.0.19045，x86_64）：Rust crate
  - Rust 1.99.1（x86_64-pc-windows-gnu）

## 许可证

Copyright 2026 Tianyu (Sky) Lu

The entire repository is licensed under the Apache License, Version 2.0 
(the "License"); you may not use any file in this repository except in 
compliance with the License. You may obtain a copy of the License at

```plaintext
http://www.apache.org/licenses/LICENSE-2.0
```

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.

## 作者

Tianyu (Sky) Lu
