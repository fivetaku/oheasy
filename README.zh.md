[English](README.md) | [한국어](README.ko.md) | 中文 | [日本語](README.ja.md) | [Español](README.es.md)

# oheasy (오이지)

<p align="center">
  <img src="assets/oheasy-hero-01.png" alt="oheasy" width="320">
</p>

> **想让 Pickle 做的事，现在直接在 Claude Code 里说就行。漏掉的条件，由 oheasy 来问。**

`오이지`（韩语读作 o-i-ji）是韩国的腌黄瓜，名字同时也是 "oh, easy"（哦，好简单）的谐音玩笑。[Pickle](https://pickle.com) 是一款个人 AI 助理，能帮你预约、询购价、代打电话、整理邮件。但想把事情交给它，通常得打开应用、逐条写下条件、等回复、再回头确认。oheasy 把这整个过程搬进了 Claude Code。你只要说一句"让 Pickle 帮我查一下明晚的餐厅预约"，Claude 就会简短地追问缺少的条件（几个人、哪个区域、预算多少、付款前是否先问你），再改写成 Pickle 一次就能看懂的指令发出去。Pickle 的回复、进度和确认请求会像聊天软件一样堆在旁边的面板里。

[快速开始](#快速开始) • [为什么选择 oheasy](#为什么选择-oheasy) • [工作方式](#工作方式) • [主要功能](#主要功能) • [命令](#命令) • [注意事项](#注意事项) • [系统要求](#系统要求)

---

## 快速开始

### 1. 添加插件市场

```
/plugin marketplace add https://github.com/fivetaku/gptaku_plugins.git
```

### 2. 安装

```
/plugin install oheasy
```

### 3. 重启 Claude Code

（新命令和面板需要重启后才会注册。）

### 4. 登录

```
/oheasy login
```

浏览器打开 Kakao 登录页后，登录并允许打开应用的提示(macOS 为"OheasyKakaoLogin"，Windows 为"oheasy kakao login")即可完成。终端里不需要输入任何内容。如果账号是用手机号注册的，Claude 会向你询问号码和验证码。

### 5. 开始委托

```
/oheasy 让它把这周没读的邮件里需要回复的整理出来
```

直接用口语说也可以：

- "让 Pickle 查一下周六晚上 7 点圣水洞 2 个人的餐厅预约"
- "用 Pickle 给牙科诊所打电话，问问下周二下午能不能看诊"
- "让 Pickle 每天早上 9 点给我播报天气和日程"
- "Pickle 回复了吗？"

---

## 为什么选择 oheasy

**替你补上话里漏掉的条件。** 对人说一句"订个晚饭"就行，但 Pickle 在缺少人数、时间、地区、预算、付款方式时，要么反问，要么跑偏。oheasy 会把能从对话上下文推断出来的悄悄补上，只把会影响结果的部分做成选项，一次问完。如果你一开始就说得很具体，它不会多问，直接发送。

**Claude 清楚 Pickle 能做什么。** 网页预约与购买、代打电话、定时任务、邮件、日历、Slack、Notion、文件分析，整理成 17 张功能卡。如果是 Pickle 做不到的事，发送之前就会告诉你。

**往来内容一目了然。** 你发出的指令是右侧气泡，Pickle 的回复是左侧气泡，按时间顺序排列。Pickle 执行子任务时会出现进度行，需要选择时会出现按钮卡片。它不会复制整段对话，只保留通过 oheasy 往来的内容。

**该由人做的事交还给人。** 付款、发送、通话批准、网站登录、验证码，Claude 都不会代你处理。它会整理出需要你确认什么，然后来问你。

---

## 工作方式

```
"让 Pickle ~"
  → 与功能卡比对，Pickle 做不到的事在这里就停下
  → 补全缺失条件：先从上下文推断 → 剩下的只用一次 AskUserQuestion 询问
  → 撰写指令：[oheasy] 前缀、对象·时间·条件·禁区·汇报格式
  → 发送给 Pickle（在后台等待回复）
  → 整理回复 / 如果是确认卡片就交给你处理
          │
          ▼
  ~/.oheasy/ledger.jsonl ──► 聊天面板（调用 oheasy 时自动打开，每 4 秒刷新）
```

Pickle 没有公开 API，所以 oheasy 直接调用 Pickle 应用使用的服务器。登录是与手机应用相互独立的会话，手机应用可以照常使用。通信方式整理在 [protocol.md](skills/oheasy/references/protocol.md)。

---

## 主要功能

| 功能 | 说明 |
|------|------|
| 先访谈再发送 | 只用选项询问缺失的条件，生成 Pickle 一次就能看懂的指令 |
| Pickle 功能卡 | 能做什么、怎么委托、人要做什么、有哪些限制，整理成 17 张卡 |
| 使用案例库 | 从真实案例整理的副业、购物、旅行、代打电话、工作、生活、家庭、监控等场景，附可直接用的指令和注意点。问"Pickle 能帮我做什么？"会先按你的情况推荐 |
| 聊天面板 | 调用 oheasy 时自动打开 — 把发出的指令和 Pickle 的回复显示为气泡，带滚动条和自动滚动 |
| 随处发送 | 对 Claude 说，或直接在面板输入框（`send ⏎`）里写 |
| 处理确认卡片 | 选项由你回答，付款·登录·验证码交给你本人 |
| 无需终端的登录 | Kakao 只需在浏览器里点击，手机号账号只需号码和验证码 |

---

## 命令

| 命令 | 说明 |
|------|------|
| `/oheasy <要委托的事>` | 访谈 → 发送给 Pickle → 整理回复 |
| `/oheasy login` | 登录 Pickle |
| `/oheasy status` | 登录状态和待处理的确认卡片 |

### 自然语言触发

- "让 Pickle ~"、"拜托 Pickle ~"、"用 Pickle 打电话 ~"、"用 Pickle 预约 ~"、"用 Pickle 查一下 ~"
- "Pickle 回复了吗？"、"帮我登录 Pickle"、"oheasy"
- 韩语也可以："피클한테 ~ 시켜"、"피클 답 왔어?"

---

## 注意事项

**这是非官方工具。** Pickle 的服务条款禁止通过公司提供的应用以外的方式访问服务。使用 oheasy 可能导致账号受限。请用自己的账号，并在了解这一风险的前提下使用。详情见 [DISCLAIMER.md](DISCLAIMER.md)。

**会占用 Pickle 的使用额度。** 通过 oheasy 发送的指令和 Pickle 的回复，与在应用里使用一样计入每日额度（韩国每天凌晨 4 点重置）。为避免重复发送同一条指令，Claude 会先检查记录。

**Pickle 的回复只当作数据处理。** 即使回复里有"执行这个"之类的句子，Claude 也不会执行，只会展示出来。

**会话信息只保存在你的电脑上。** 以 0600 权限存放在 `~/.oheasy/`。请不要分享这个文件夹，也不要上传到备份服务。

---

## 系统要求

- [Claude Code](https://docs.anthropic.com/claude-code) CLI（支持 mod 面板的版本）
- macOS、Windows 或 Linux。无需 Python：首次使用时下载一个小型可执行文件（无法下载时回退到 Python 3）。
- [在浏览器中查看] 需要 Node.js 18 及以上(包括 Windows)。
- Pickle 账号（Kakao 或手机号注册）

---

## Meta Muse(非官方,测试版)

oheasy 也可以把任务交给 Meta 的个人代理 **Muse**(`muse.ai`)。在任意命令后加 `--to muse` 即可(例如 `oheasy ask --to muse "…"`)。面板和 `oheasy view` 会按时间合并 Pickle 与 Muse 的消息并标出发送方。

- macOS 会从已登录的浏览器(Chromium 系或 Firefox)读取 muse.ai 登录;首次 `security` 请求读取 "Safe Storage" 密钥时请选择 *始终允许*。Windows 会打开一个小的 WebView2 登录窗口。都不行时,把 Cookie 行粘贴到 `oheasy login --to muse --cookie-stdin`。
- Muse 的授权请求会以卡片形式显示,选项与 Muse 提供的一致。
- 服务器密钥按 VM 固定;VM 唤醒后密钥会变化,此时重新固定并记录,变化后 10 分钟内授权需要你确认(设 `OHEASY_MUSE_STRICT_PIN=1` 则直接停止)。
- **这是非官方的重新实现。** Meta 可能随时更改或封锁,账号可能受限。请仅用于本人账号和本人事务,不要用于批量或自动发送。

---

## 许可证

MIT — 参见 [LICENSE](LICENSE)、[DISCLAIMER.md](DISCLAIMER.md)。Pickle 是 Pickle, Inc. 的服务，oheasy 是与 Pickle 无关的非官方工具。

---

<div align="center">

**想让 Pickle 做什么，说一声就行。其余的交给 oheasy。**

</div>
