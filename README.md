<div align="center">

# Convenient GPU Manager

A lightweight GPU job scheduler

[![Crates.io Version](https://img.shields.io/crates/v/cgm)](https://crates.io/crates/cgm)
[![Crates.io Size](https://img.shields.io/crates/size/cgm)](https://crates.io/crates/cgm)
[![GitHub License](https://img.shields.io/github/license/Ying-Luan/cgm)](LICENSE)
[![Codacy Badge](https://app.codacy.com/project/badge/Grade/8853a13a90ac4417b70c544c297655ac)](https://app.codacy.com/gh/Ying-Luan/cgm/dashboard?utm_source=gh&utm_medium=referral&utm_content=&utm_campaign=Badge_grade)

[![CI](https://github.com/Ying-Luan/cgm/actions/workflows/ci.yml/badge.svg)](https://github.com/Ying-Luan/cgm/actions/workflows/ci.yml)
[![Netlify Status](https://api.netlify.com/api/v1/badges/b9789d11-a8a1-41f1-b360-7d34acdff1ab/deploy-status)](https://app.netlify.com/projects/cgm-docs/deploys)

[English](README.md) | [中文](README_zh.md)

[Usage Docs](https://cgm.yingluan.cc/usage/) | [使用文档](https://cgm.yingluan.cc/zh-cn/usage/)

[GitHub](https://github.com/Ying-Luan/cgm) | [Gitee](https://gitee.com/ying_luan/cgm)

</div>

---

## Features

* Multi-user GPU resource sharing with automatic queuing and scheduling
* Automatic allocation of idle GPUs and `CUDA_VISIBLE_DEVICES` setup
* Automatic detection of external GPU usage to avoid resource conflicts
* Environment and working directory snapshots, compatible with conda, venv, etc.
* Job lifecycle management: submit, cancel, delete, and view logs
* Personal and system daemon modes
* Job dependencies
* Jobs without GPU allocation
* Persistent configuration defaults

## Project Structure

```text
cgm/
├── .github/
│   ├── workflows/
│   │   ├── ci.yml
│   │   └── release.yml
│   └── renovate.json
├── src/
│   ├── cli.rs               # CLI module entry, defines command structure
│   ├── cli/
│   │   ├── cancel.rs        # cgm cancel
│   │   ├── completion.rs    # cgm completion
│   │   ├── config.rs        # cgm config
│   │   ├── delete.rs        # cgm delete
│   │   ├── hold.rs          # cgm hold
│   │   ├── info.rs          # cgm info
│   │   ├── list.rs          # cgm list
│   │   ├── log.rs           # cgm log
│   │   ├── release.rs       # cgm release
│   │   ├── rerun.rs         # cgm rerun
│   │   ├── start.rs         # cgm start
│   │   ├── status.rs        # cgm status
│   │   ├── stop.rs          # cgm stop
│   │   ├── submit.rs        # cgm submit
│   │   └── utils.rs         # CLI shared helpers
│   ├── client.rs            # Socket client for daemon communication
│   ├── config.rs            # Configuration module entry
│   ├── config/
│   │   ├── load.rs          # Configuration loading and merging
│   │   ├── manage.rs        # Configuration management
│   │   ├── path.rs          # Configuration path resolution
│   │   └── validate.rs      # Configuration validation
│   ├── constants.rs         # Global constants
│   ├── daemon.rs            # Daemon module entry
│   ├── daemon/
│   │   ├── control.rs       # Cancel/stop events and senders
│   │   ├── executor.rs      # Job execution and mpsc lifecycle control
│   │   ├── process.rs       # Daemon start/stop
│   │   ├── scheduler.rs     # Scheduler trait and common functions
│   │   ├── scheduler/
│   │   │   ├── fifo.rs      # FIFO scheduler
│   │   │   └── greedy.rs    # Greedy scheduler
│   │   └── server.rs        # Socket request handling
│   ├── db.rs                # Database module entry
│   ├── db/
│   │   ├── migrate.rs       # Database schema validation and migration
│   │   ├── operations.rs    # SQLite CRUD
│   │   └── schema.rs        # Database schema
│   ├── hardware.rs          # Hardware module entry
│   ├── hardware/
│   │   └── gpu.rs           # GPU state management
│   ├── macros.rs            # Macro definitions
│   ├── main.rs              # Program entry point
│   ├── monitor.rs           # Status display (show_status, show_list)
│   ├── os.rs                # User info and permission checks
│   ├── runtime.rs           # Daemon mode, identity, and runtime metadata
│   ├── runtime/
│   │   ├── identity.rs      # Socket peer credentials and authorization
│   │   ├── paths.rs         # State paths and permissions
│   │   └── socket.rs        # Machine-wide abstract socket
│   ├── types.rs             # Types module entry
│   ├── types/
│   │   ├── config.rs        # Configuration types, scope, and source
│   │   ├── daemon.rs        # Daemon mode, state, and metadata
│   │   ├── gpu.rs           # GpuInfo, GpuState
│   │   ├── ipc.rs           # IPC message types
│   │   ├── job.rs           # Job, JobStatus
│   │   └── scheduler.rs     # Scheduler type definitions
│   └── utils.rs             # Shared helper functions
├── website/
├── .gitignore
├── Cargo.lock
├── Cargo.toml
├── cliff.toml
├── dist-workspace.toml
├── install.sh
├── LICENSE
├── Makefile
├── README_zh.md
└── README.md
```

## Prerequisites

* `Linux` OS
* NVIDIA GPU and driver
* `Cargo` (only for building from source or using `cargo install`)
* `less` (only for viewing logs)
* `make` (only for using make install)

## Installation

### Install a Prebuilt Release (Recommended)

> Users in China can use the Gitee mirror:
>
> User installation: `curl --proto '=https' --tlsv1.2 -LsSf https://raw.giteeusercontent.com/ying_luan/cgm/raw/master/install.sh | CGM_INSTALL_MODE=user CGM_MIRROR=gitee bash`
>
> System installation: `curl --proto '=https' --tlsv1.2 -LsSf https://raw.giteeusercontent.com/ying_luan/cgm/raw/master/install.sh | sudo CGM_INSTALL_MODE=system CGM_MIRROR=gitee bash`

```bash
# User installation ~/.local/bin/cgm
curl --proto '=https' --tlsv1.2 -LsSf https://raw.githubusercontent.com/Ying-Luan/cgm/master/install.sh | CGM_INSTALL_MODE=user CGM_MIRROR=github bash

# System installation /usr/local/bin/cgm
curl --proto '=https' --tlsv1.2 -LsSf https://raw.githubusercontent.com/Ying-Luan/cgm/master/install.sh | sudo CGM_INSTALL_MODE=system CGM_MIRROR=github bash
```

Bash completion is installed by default when possible. To skip it, append `-s -- --no-completion` to the `bash` command in the pipeline.

### Install with cargo

```bash
cargo install cgm
```

### Build from Source

> Users in China may use the Gitee mirror: `git clone https://gitee.com/ying_luan/cgm.git`

Method 1: Use `make`

```bash
git clone https://github.com/Ying-Luan/cgm.git
cd cgm
make install MODE=user
# Or: make install MODE=system
# Skip Bash completion: make install MODE=user COMPLETION=0
```

Method 2: Manual build

```bash
git clone https://github.com/Ying-Luan/cgm.git
cd cgm
cargo build --release
sudo cp target/release/cgm /usr/local/bin/
sudo chmod +x /usr/local/bin/cgm
```

## Usage

Full command documentation: [Command Reference](https://cgm.yingluan.cc/usage/)

Quick Reference for Common Commands:

```bash
cgm start --user                                # Start the daemon
cgm config set submit.detach true               # Set a persistent default
cgm submit --name train -g 1 -- python main.py  # Submit job
cgm rerun 1 -c e,d                              # Rerun with current environment and working directory
cgm status                                      # View daemon and GPU status
cgm list                                        # List jobs
cgm info 1                                      # View job details
cgm log 1                                       # View log
cgm cancel 1                                    # Cancel job
cgm stop                                        # Stop the daemon
```

### Daemon Logs

```bash
cat ~/.local/state/cgm/cgm.out   # Personal daemon
sudo cat /var/lib/cgm/cgm.err    # System daemon
```
