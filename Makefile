.PHONY: list check check-ci check-mode check-completion build check-daemon install reinstall uninstall

# Resolve install paths and privileges for the selected mode.
ifeq ($(MODE),user)
BIN = $(HOME)/.local/bin/cgm
SUDO =
else
BIN = /usr/local/bin/cgm
SUDO = $(shell if [ "$$(id -u)" -ne 0 ]; then echo sudo; fi)
endif

COMPLETION ?= 1

# List all available commands
list:
	@echo "Available commands:"
	@echo "  list             - List all available commands"
	@echo "  check            - Run formatting, lint, and test checks"
	@echo "  check-ci         - Run CI checks"
	@echo "  check-mode       - Check if MODE is set to user or system"
	@echo "  check-completion - # Check whether Bash completion installation is enabled"
	@echo "  build            - Build the release binary"
	@echo "  check-daemon     - Check if cgm daemon is running"
	@echo "  install          - Build and install cgm (MODE=user or MODE=system; COMPLETION=0 skips completion)"
	@echo "  reinstall        - Stop daemon, install the new binary, then start daemon"
	@echo "  uninstall        - Remove cgm"

# Run formatting, lint, and test checks
check:
	cargo fmt -- --check
	cargo clippy --all-targets -- --force-warn clippy::too_many_arguments
	cargo test

# Run CI checks
check-ci: export CARGO_TERM_COLOR = always
check-ci: export CARGO_BUILD_WARNINGS = deny
check-ci:
	cargo fmt -- --check
	cargo clippy --locked --all-targets
	cargo test --locked

# Check if MODE is set to user or system
check-mode:
	@case "$(MODE)" in \
		user|system) \
			;; \
		*) \
			echo "Error: specify MODE=user or MODE=system" >&2; \
			exit 1 \
			;; \
	esac

# Check whether Bash completion installation is enabled.
check-completion:
	@case "$(COMPLETION)" in \
		0|1) ;; \
		*) echo "Error: specify COMPLETION=0 or COMPLETION=1" >&2; exit 1 ;; \
	esac

# Build the release binary
build:
	cargo build --release

# Check if cgm daemon is running
check-daemon: build
	@./target/release/cgm status --quiet; status=$$?; \
	case $$status in \
	  0) echo "Error: daemon socket occupied" >&2; exit 1;; \
	  1) ;; \
	  *) echo "Error: cannot verify daemon status (exit $$status)" >&2; exit 1;; \
	esac

# Build and install cgm (MODE=user or MODE=system)
install: check-mode check-completion check-daemon build
	$(SUDO) install -D -m 0755 ./target/release/cgm "$(BIN)"
	@echo "Installed to $(BIN)"
ifeq ($(COMPLETION),1)
	@$(SUDO) "$(BIN)" completion bash --install "$(MODE)" || \
		echo "Warning: Failed to install Bash completion." >&2
endif

# Stop daemon, install the new binary, then start daemon
reinstall: check-mode check-completion
	-$(SUDO) cgm stop
	$(MAKE) install MODE="$(MODE)" COMPLETION="$(COMPLETION)"
	$(SUDO) cgm start --$(MODE)

# Remove cgm
uninstall: check-mode check-daemon
	$(SUDO) rm -f "$(BIN)"
	@echo "Uninstalled from $(BIN)"
