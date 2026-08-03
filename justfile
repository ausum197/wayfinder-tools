# Wayfinder workspace tasks. Run `just` (no args) to list them.

# List available recipes.
default:
    @just --list

# Build the whole workspace.
build:
    cargo build --workspace

# Build optimized release binaries.
build-release:
    cargo build --workspace --release

# Run every test in the workspace.
test *args:
    cargo nextest run --workspace {{args}}

# Format the whole workspace.
fmt:
    cargo fmt --all

# Fail if anything is unformatted.
fmt-check:
    cargo fmt --all --check

# Lint with warnings promoted to errors.
clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# Pre-commit gate: formatting, lints, tests.
check: fmt-check clippy test

# Run the TUI (e.g. `just tui .scratch`).
tui *args:
    cargo run --bin wayfinder -- {{args}}

# Print the text overview (e.g. `just ls .scratch --all`).
ls *args:
    cargo run --bin wayfinder-ls -- {{args}}

# Generate the static HTML site (e.g. `just html .scratch --watch`).
html *args:
    cargo run --bin wayfinder-html -- {{args}}

# Coverage summary in the terminal (via nextest).
coverage:
    cargo llvm-cov nextest --workspace --ignore-filename-regex 'tests\.rs$' --summary-only

# Write and open an HTML coverage report.
coverage-html:
    cargo llvm-cov nextest --workspace --ignore-filename-regex 'tests\.rs$' --html --open

# Write lcov.info for CI / editor integrations.
coverage-lcov:
    cargo llvm-cov nextest --workspace --ignore-filename-regex 'tests\.rs$' --lcov --output-path lcov.info

# Remove build and coverage artifacts.
clean:
    cargo clean
    rm -f lcov.info
