<div align="center">

# CGM 命令参考

[English](USAGE.md) | [中文](USAGE_zh.md)

</div>

---

## 目录

* [启动守护进程](#启动守护进程)
* [关闭守护进程](#关闭守护进程)
* [提交任务](#提交任务)
  * [关于环境变量引用](#关于环境变量引用)
* [重新运行任务](#重新运行任务)
* [取消任务](#取消任务)
* [删除任务](#删除任务)
* [查看状态](#查看状态)
* [查看任务列表](#查看任务列表)
* [查看任务信息](#查看任务信息)
* [查看任务日志](#查看任务日志)
* [配置](#配置)
  * [初始化配置](#初始化配置)
  * [设置配置值](#设置配置值)
  * [删除配置值](#删除配置值)
  * [获取配置值](#获取配置值)
  * [查看配置](#查看配置)
  * [验证配置](#验证配置)
  * [查看配置路径](#查看配置路径)
  * [优先级](#优先级)

## 启动守护进程

```bash
cgm start [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |
| `--system` | | `false` | 以 root 启动系统守护进程 | |
| `--user` | | `false` | 以非 root 用户启动个人守护进程 | |
| `--force` | `-f` | `false` | 重建数据库并删除默认任务日志 | ` ` |
| `--gpus <GPU_LIST>` | `-g <GPU_LIST>` | `all` | 指定 CGM 管理的 GPU 列表，逗号分隔，如 "0,1,2,3" 或 "all" 表示全部 GPU | `start.gpus` |
| `--interval <N>` | `-i <N>` | `10` | 设置调度间隔（秒） | `start.interval` |
| `--max-cpu-jobs <N>` | ` ` | `4` | 零 GPU 任务的最大并发数；0 禁止启动此类任务 | `start.max_cpu_jobs` |
| `--scheduler <NAME>` | `-s <NAME>` | `greedy` | 指定调度策略。可选值：greedy、fifo | `start.scheduler` |
| `--threshold <N>` | `-t <N>` | `10` | 设置 GPU 内存使用率阈值(%)。超过此值认为被外部占用 | `start.threshold` |

## 关闭守护进程

```bash
cgm stop [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |
| `--force` | `-f` | `false` | 终止已登记的活动任务并等待收尾 | ` ` |

仅 daemon owner 或 root 可以停止守护进程。

## 提交任务

```bash
cgm submit [OPTIONS] -- <COMMAND>
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |
| `--allow-gpus <ID,ID,...>` | `-G <ID,ID,...>` | ` ` | 限制任务可使用的 GPU ID，使用逗号分隔 | `submit.allow_gpus` |
| `--depends-on <ID,ID,...>` | `-D` | ` ` | 指定必须成功完成的前置任务，使用逗号分隔 | ` ` |
| `--detach` | `-d` | `false` | 开启分离模式。任务提交后立即返回，不阻塞终端 | `submit.detach` |
| `--follow` | ` ` | `true` | 任务提交后打开 `less`，阻塞终端 | `submit.detach` |
| `--hold` | ` ` | `false` | 提交后处于挂起状态 | ` ` |
| `--id` | ` ` | `false` | 只输出新任务 ID 并立即返回 | ` ` |
| `--log <PATH>` | `-l <PATH>` | ` ` | 指定日志文件路径 | ` ` |
| `--name <NAME>` | ` ` | ` ` | 可选任务名称 | ` ` |
| `--require-gpus <N>` | `-g <N>` | `1` | 指定申请的 GPU 数量；`0` 表示不申请 GPU | `submit.required_gpus` |
| `--tty[=true\|false]` | `-t` | `false` | 为标准输出和错误输出使用伪终端 | `submit.tty` |

### 示例

```bash
cgm submit -g 1 -- python main.py

first=$(cgm submit --id -- python preprocess.py)
second=$(cgm submit --id --depends-on "$first" -- python train.py)
third=$(cgm submit --id --depends-on "$second" -- python evaluate.py)
```

### 关于环境变量引用

如果希望任务运行时才展开环境变量（例如 `CUDA_VISIBLE_DEVICES`），需要用单引号包裹，阻止当前 shell 提前展开。

错误示例（会被当前 shell 展开）：

```bash
cgm submit -- echo $CUDA_VISIBLE_DEVICES
```

正确示例：

```bash
cgm submit -- echo '$CUDA_VISIBLE_DEVICES'
```

单引号内的内容不会被 shell 解析，`$CUDA_VISIBLE_DEVICES` 会作为字面字符串传给 `cgm`，由任务执行时的 shell 展开。

## 重新运行任务

```bash
cgm rerun <JOB_ID> [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |
| `--allow-gpus <ID,ID,...>` | `-G <ID,ID,...>` | ` ` | 覆盖新任务允许使用的 GPU ID，使用逗号分隔 | ` ` |
| `--current <FIELDS>` | `-c <FIELDS>` | ` ` | 使用当前环境变量（`env`/`e`）和/或工作目录（`dir`/`d`），使用逗号分隔 | ` ` |
| `--depends-on <ID,ID,...>` | `-D` | ` ` | 指定新任务的前置任务，使用逗号分隔 | ` ` |
| `--detach` | `-d` | `false` | 开启分离模式。提交后不打开日志查看器 | `rerun.detach` |
| `--follow` | ` ` | `true` | 任务提交后打开 `less`，阻塞终端 | `rerun.detach` |
| `--hold` | ` ` | `false` | 新任务创建后处于挂起状态 | ` ` |
| `--id` | ` ` | `false` | 只输出新任务 ID 并立即返回 | ` ` |
| `--log <PATH>` | `-l <PATH>` | ` ` | 指定新任务日志路径 | ` ` |
| `--name <NAME>` | ` ` | ` ` | 覆盖源任务名称 | ` ` |
| `--require-gpus <N>` | `-g <N>` | ` ` | 覆盖新任务申请的 GPU 数量；`0` 表示不申请 | ` ` |
| `--tty[=true\|false]` | `-t` | ` ` | 覆盖伪终端设置 | ` ` |

重新运行会保留源任务允许使用的 GPU ID，但不会继承源任务依赖。

## 挂起任务

```bash
cgm hold <ID>... [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |

## 解除挂起

```bash
cgm release <ID>... [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |

## 取消任务

```bash
cgm cancel <ID>... [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |
| `--force` | `-f` | `false` | 强制停止。即使任务正在运行也停止 | ` ` |

## 删除任务

```bash
cgm delete [ID]... [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |
| `--all` | `-a` | `false` | 删除所有已终止的任务（completed / failed / cancelled） | ` ` |
| `--status <STATUS>` | `-s <STATUS>` | ` ` | 按状态删除，逗号分隔。可选值：`completed`、`failed`、`cancelled` | ` ` |
| `--yes` | `-y` | `false` | 跳过删除确认 | ` ` |

ID 列表与 `--all` / `--status` 互斥，三者只能指定其一。

## 查看状态

```bash
cgm status [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |
| `--quiet` | | `false` | cgm 已运行时退出码为 0，未运行时为 1，检查出错时为 2 | |

## 查看任务列表

```bash
cgm list [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |
| `--all` | `-a` | `false` | 显示全部任务 | ` ` |
| `--command-length <N>` | ` ` | `32` | 紧凑格式下命令的最大长度，必须大于 3 | `list.command_length` |
| `--limit <N>` | ` ` | `20` | 显示最新的 N 条任务 | `list.limit` |
| `--long-format` | `-l` | `false` | 显示完整字段名和完整命令 | ` ` |
| `--name <NAME>` | ` ` | ` ` | 按任务名称的字面子串过滤，区分大小写 | ` ` |

`--all` 与 `--limit` 互斥，只能指定其一。

## 查看任务信息

```bash
cgm info <JOB_ID> [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |
| `--env` | `-e` | `false` | 显示全部保存的环境变量及其值 | ` ` |

## 查看任务日志

```bash
cgm log <JOB_ID> [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |

## 配置

```bash
cgm config [OPTIONS] <COMMAND>
```

| 参数名称 | 简写 | 默认值 | 说明 |
| ------- | ---- | ----- | ---- |
| `--system` | ` ` | `false` | 操作系统配置（仅 root） |

### 初始化配置

```bash
cgm config init [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 |
| ------- | ---- | ----- | ---- |
| `--force` | `-f` | `false` | 覆盖已有的配置文件 |

### 设置配置值

```bash
cgm config set <KEY> <VALUE> [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 |
| ------- | ---- | ----- | ---- |

即使没有先执行 `init`，`set` 也会创建最小配置。

### 删除配置值

```bash
cgm config unset <KEY> [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 |
| ------- | ---- | ----- | ---- |

### 获取配置值

```bash
cgm config get <KEY> [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 |
| ------- | ---- | ----- | ---- |
| `--effective` | `-e` | `false` | 显示合并后的有效值 |
| `--source` | `-s` | `false` | 显示值的来源 |

### 查看配置

```bash
cgm config show [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 |
| ------- | ---- | ----- | ---- |
| `--effective` | `-e` | `false` | 显示合并后的完整有效配置 |
| `--source` | `-s` | `false` | 显示值的来源 |

以表格形式展示所有配置值。

### 验证配置

```bash
cgm config validate [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 |
| ------- | ---- | ----- | ---- |

### 查看配置路径

```bash
cgm config path [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 |
| ------- | ---- | ----- | ---- |

### 优先级

运行时的优先级为：显式命令行参数 > 所选配置文件 > 内置默认值。

## Shell 补全

```bash
cgm completion <SHELL> [OPTIONS]
```

| 参数名称 | 简写 | 默认值 | 说明 | 配置键 |
| ------- | ---- | ----- | ---- | --- |
| `--install <SCOPE>` | ` ` | ` ` | 安装到 `user` 或 `system`；不指定时输出到 stdout | ` ` |
