# dotStacK — M2 UI 接力卡（2026-12-20）

## 交接基线
- 仓库：https://github.com/rampageX/dotStacK
- 已验收分支：`test/m0-gpu`；验收记录提交 `b00a5dc15266f4fe535c5cb129ce57ba66b8d748`。
- M1.3 核心实测基线 `e4e0cff437b34a9236268d2b59aecbe2efb2160f`；色彩补测 `f9ffed94b6cafa89ac6a5573bf50f3197c189b3b`（只修改测试脚本/素材，核心不变）。8/8 实机通过，Windows CI 17/17 单元测试通过。
- 详细验收：docs/M0-RTX4080.md、docs/M02.md、docs/M03.md、docs/M11.md、docs/M12.md、docs/M13.md。原始报告留在本次项目聊天中。
- 不合并 main，不发布；建议从已验收测试分支新建 `test/m2-ui`，保留 M1 基线。

## M2 架构与边界
- 当前 dotStacK 是 Rust 单 crate：src/engine.rs 负责 Project/Source/Slot/PixelRect、probe_media、display_geometry、preset_layout、Project::plan；src/bin/dotstack-m1.rs 是 CLI 验收工具（plan/render/selftest）。M1 导出路径已验收，UI/实时预览未实现。
- 参考自有 dotOrcA 仓库的 Rust core + CUI GUI + bridge 分层：crates/core、crates/gui、crates/gui/src/main.rs、build.rs、bridge。借鉴其原生窗口、消息/后台任务、便携设置、DPI、暗色、日志等成熟机制；不要照搬压缩器业务或重写已验收引擎。建议逐步抽取共享 render/probe 服务，保持 CLI 回归测试；不重新引入 .NET。
- UI 与导出共享同一个 Project、坐标、裁剪及时间模型。GPU First：NVDEC → CUDA/Vulkan 互操作 → libplacebo 裁剪缩放/合成 → CUDA NVENC；视频帧不允许静默 hwdownload 或软件编码。旋转/SAR 仅必要时增加 GPU 归一化；静态图/GIF 允许局部 CPU 解码/上传。预览路径需要独立验证，不能因导出已通过就声称预览直通。
- 使用特别版 FFmpeg/ffprobe：`E:\EnCoder\FFMpeg\git\bin\ffmpeg.exe` 及同目录 ffprobe；保留路径配置。已验收 Vulkan disable_multiplane=1、disable_host_image_copy=1；不要擅自移除。
- 输出 HEVC/AV1 10bit（P010），H.264 8bit（NV12），SDR BT.709 limited；HDR 明确拒绝，留后续。色彩未标记时只推断缺失字段（HD 709、SD 601），UI 显示并确认假设。编码器由能力探测控制；当前机器不支持的 AV1 硬编显示不可用，HEVC/H.264 可测，不允许 CPU 偷跑。

## 明天优先实现
1. 阅读本项目对话中 v1.0 项目计划和 UI 概念图（预设布局参考图、4 路上限、间距/边框填色可选），先确认 UI 原型和窗口控件布局；参考 OrcA 的视觉语言但以视频操作便利性为主。
2. Rust+CUI 原生窗口、1–4 格任意导入视频/静态图片/GIF（拖放、替换、清空），源信息、12 种预设布局、自由矩形编辑、中心/手动裁剪、Cover/Contain、画布分辨率/背景色/间距/外围留边。
3. 预览画布与最终导出坐标一致：统一 upright square-pixel 坐标，选格、拖动、缩放、裁剪反馈；先证明 GPU 预览及刷新链路，再谈交互流畅度。不要把 CPU 参考采样当作正式预览实现。
4. 时间轴/主路 FPS、入出点、偏移、短路冻结或填底、单路音频；预览/导出的时间策略共用 M1 已验证逻辑。
5. 工程 JSON 打开/保存，导出选项、进度/日志、取消/错误保留、已存在文件保护。优先形成能真正操作并导出的 UI 测试包，不能只交付静态 mockup。
6. UI 验收按功能成批组织，避免每个控件单独发包；Windows CI、原 M1 单元/回归不破坏，实机验证 GPU 链路/性能/传输边界。唯一 SHA 命名 ZIP 包含所有必需文件、双击入口及自动生成的报告 ZIP；不要让老P手选日志。LF 文本。主分支及正式发布仍需老P授权。

## 验收数据（RTX 4080）
- 普通两路 58.23 FPS；三个不等矩形 54.24；混合视频/静态图/GIF 49.11；P010 时间/音频 87.65；NV12 时间/音频 87.57。
- 四路旋转/SAR/crop 38.24；组合旋转/SAR/AV1/间距 47.51；SDR 四路色彩转换 45.88 FPS。
- 几何 28 组 YUV 采样最大误差 2/1023；SDR 16 组 YUV 采样全部证明真实转换而非改标签，最大误差 5/1023；核查日志 CUDA 输入、Vulkan 导入、CUDA NVENC，未见 hwdownload。以上为导出测试成绩，不代表 UI 预览 FPS。
