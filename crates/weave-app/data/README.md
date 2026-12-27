# 搜索拼音数据

`unihan-pinyin-16.0.0.bin` 唯一的读音来源是 Unicode 16.0.0 官方 `Unihan.zip` 中的 `Unihan_Readings.txt`。合并 `kMandarin`、`kHanyuPinyin`、`kHanyuPinlu`、`kTGHZ2013` 和 `kXHC1983` 五个字段，覆盖常见多音字。字段格式见 [Unicode 16.0.0 UAX #38](https://www.unicode.org/reports/tr38/tr38-37.html)。数据适用 [Unicode License V3](../../../resources/legal/pinyin-data/UNICODE-LICENSE.txt)。

从 [Unicode 官方地址](https://www.unicode.org/Public/16.0.0/ucd/Unihan.zip) 获取归档。归档的 SHA-256 为 `b8f000df69de7828d21326a2ffea462b04bc7560022989f7cc704f10521ef3e0`。在仓库根目录运行以下命令，用 Python 3.9+ 标准库离线重生成。生成器先校验归档摘要。

```sh
python3 crates/weave-app/tools/generate-unihan-pinyin.py /path/to/Unihan.zip
```

归档中的 `Unihan_Readings.txt` 的 SHA-256 为 `c307b7358c73ca9d17c75c6b75a462f1797067b0ab5eccf0d7bed724bcd86ce6`。生成物覆盖 41,847 个代码点，共 229,010 字节，SHA-256 为 `869655b404cf1d8173609bb0d05b87e6c84244956e4051f196733aba7fb183a5`。

生成器去掉声调，将 `ü` 保存为 `v`，将 `ê` 保存为 `e`。每个字符的读音去重后排序，相同读音集合只保存一份。文件含两个小端 `u16` 头字段，依次为页索引项数和已占用页数。页索引使用从 1 起算的页号，每页对应 256 个代码点，逐个保存小端 `u16` 读音偏移量。页号和偏移量中的 `0` 均表示没有读音。每项读音偏移指向记录的 `u8` 字节数，后接空格分隔的 ASCII 音节。Rust 编译时嵌入数据，运行时按代码点直接查找。
