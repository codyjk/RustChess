#!/bin/sh
# Finds Rust source files that no module declares ("orphans"). The compiler ignores
# these files, so their code and tests never run. `make modules` runs this script.
#
# The project uses only the mod.rs layout (the clippy lint self_named_module_files
# enforces it). So the script knows the parent of each file:
# - src/b.rs and src/a/mod.rs are declared in src/lib.rs or src/main.rs.
# - src/a/b.rs and src/a/b/mod.rs are declared in src/a/mod.rs.
#
# Limits. The script reads each parent file line by line, so:
# - It does not support #[path]. It fails if any source file uses #[path].
# - It accepts a `mod x;` line inside a /* */ block comment.
# - It accepts a `mod x;` line inside an inline `mod y { ... }` block.
# - It does not check benches/ or src/bin/.
set -e

# Run from the repository root, so that the relative paths below are correct.
cd "$(dirname "$0")/.."

status=0
list=$(mktemp)
trap 'rm -f "$list"' EXIT

roots="src common/src precompile/src"

for root in $roots; do
    if [ ! -d "$root" ]; then
        echo "check-orphans: missing folder $root" >&2
        exit 1
    fi
done

# shellcheck disable=SC2086
if grep -rn '#\[path' $roots; then
    echo "check-orphans: #[path] is not supported (see the lines above)" >&2
    exit 1
fi

for root in $roots; do
    find "$root" -name '*.rs' ! -path "$root/lib.rs" ! -path "$root/main.rs" | sort >"$list"
    while IFS= read -r file; do
        case "$file" in
            */mod.rs)
                name=$(basename "$(dirname "$file")")
                dir=$(dirname "$(dirname "$file")")
                ;;
            *)
                name=$(basename "$file" .rs)
                dir=$(dirname "$file")
                ;;
        esac
        if [ "$dir" = "$root" ]; then
            parents="$root/lib.rs $root/main.rs"
        else
            parents="$dir/mod.rs"
        fi
        declared=no
        for parent in $parents; do
            if [ -f "$parent" ] && grep -Eq \
                "^[[:space:]]*(#\[[^]]*\][[:space:]]*)*(pub(\([^)]*\))?[[:space:]]+)?mod[[:space:]]+(r#)?$name[[:space:]]*;" \
                "$parent"; then
                declared=yes
            fi
        done
        if [ "$declared" = no ]; then
            echo "orphan: $file (not declared in $parents)" >&2
            status=1
        fi
    done <"$list"
done

if [ "$status" -eq 0 ]; then
    echo "No orphan modules."
fi
exit "$status"
