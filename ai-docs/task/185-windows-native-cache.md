# 185 — Windows 原生缓存诊断

- 状态：done
- 依赖：184
- 优先级：P1
- 创建 / 更新：2026-12-27 / 2026-12-27

## 目标与验收

[三平台暖打包](https://github.com/VibeSTEM/caret/actions/runs/52000014123) 中 Windows Rust 17 次命中、零未命中，原生 ccache 158 次调用全部不可缓存。工作区原生也有 203 次不可缓存。须先取得具体原因，再验证修复，避免误改 Rust 或推断调试符号参数存在问题。

- [x] 手动诊断只选 Windows，执行真实构建、manifest、搬迁检查与归档。普通手动三平台、定时 Linux 保持原范围。
- [x] 核对分类，验证修复后的原生缓存复用和耗时。仅汇总统计和受限选项名，不归档原始日志。

## 验证与评审

两位 gpt-6.1-terra（medium）核对旧日志、CMake 与 Kit，确认汇总不足以判定具体选项。
两位原评审复核 Windows 诊断步骤，按反馈限制选项白名单、日志缺失或零匹配时报错，诊断报告失败不阻断原有打包验证。actionlint 与 diff 检查通过。本机无 PowerShell，需在真实 runner 上验证。
gpt-6.2-sol（medium）独立终审 8e5d1fd 起四文件无阻塞，核对三组矩阵、合成日志和失败路径。带值选项只报告分类，保留实际参数隐私。

## 修复与验证

[Windows 首次诊断](https://github.com/VibeSTEM/caret/actions/runs/52001098596) 158 次全为 unsupported_compiler_option。托管 CMake 4.4.3 的 Windows-Clang.cmake 将 -MD、-MT、-MF 用 -clang: 转发。仅在 Ninja、Windows、clang-cl、ccache 与该参数组合下改回 Windows-MSVC.cmake 的 /showIncludes 和 msvc 依赖格式，不跳过依赖扫描。打包验证读取 Ninja deps 确认记录 qobject.h。定位类别后移除临时日志采集，单平台手动入口保留 verbose 统计。
两位原分领域代理复核相对 8e5d1fd 五文件，无阻塞。托管 CMake -P 验证目标组合及非 Windows、非 ccache、非 MSVC 前端、其他生成器、其他 depfile 参数六种条件。cargo format --check、cargo lint cmake --check、actionlint、diff 检查通过。qobject.h 验证针对实际依赖图，不覆盖所有头文件变更。
gpt-6.2-sol（medium）独立复核五文件，无阻塞。临时交叉夹具使用托管 CMake、clang-cl 22.1.7 和名为 ccache 的透传启动器生成两类 COFF 对象，Ninja 记录共享头，改头后 C 与 C++ 两对象都计划重编。该夹具未测实际 ccache。

## 主线跨 runner 对照

[修复 PR 316](https://github.com/VibeSTEM/caret/pull/316) 合入后的 a85217d1 上，两个 Windows 2022 runner 各完成一次真实打包，均通过 Ninja 头依赖、manifest、搬迁和归档验证。两轮均有 158 次原生调用，Rust 可缓存编译均为 17/17 命中。下表的首轮指新原生缓存首次写入，两个作业时间都不含排队。

| Windows 打包 | 原生命中 / 可缓存调用 | 构建安装 | 完整作业 |
| --- | ---: | ---: | ---: |
| [首轮](https://github.com/VibeSTEM/caret/actions/runs/52004278148) | 0/150 | 169 秒 | 264 秒 |
| [暖轮](https://github.com/VibeSTEM/caret/actions/runs/52004885800) | 139/150 | 41 秒 | 147 秒 |

第二轮恢复相同 release 键，命中率 92.67%，11 次未命中。另有 8 次因不支持的选项不可缓存，未放宽依赖验证。单组实测完整作业减少 117 秒（44.3%）。本组仅测 Windows release，未在依赖协议变更后重测 Windows 全工作区与 sanitizer。三平台 Rust 对照单列于[任务 184](184-ci-warm-pipelines.md)。

任务 184 和 185 的三份收尾文档由两位 gpt-6.1-terra（medium）按测试及缓存领域复核，gpt-6.2-sol（medium）独立终审，核对作业 JSON 和日志，无阻塞。已按建议明确原生命中统计口径并补上任务间链接。
