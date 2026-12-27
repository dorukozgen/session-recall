#!/bin/sh
# Takes every path through bin/session-recall, with the system, the network and
# the compiler replaced by stand-ins. Run it as: sh tests/launcher.sh
set -u

repository=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
plugin="$work/a plugin"
mkdir -p "$plugin/bin" "$work/tools" "$work/system" "$work/server"
cp "$repository/bin/session-recall" "$plugin/bin/"
cp "$repository/Cargo.toml" "$plugin/"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$repository/Cargo.toml" | head -n 1)
# The launcher is run by /bin/sh, which can be one that knows the processor.
cache="$work/cache/session-recall/$version$(env -i /bin/sh -c 'echo "${HOSTTYPE:+-$HOSTTYPE}"')"

# Only these programs exist, so that nothing real is used by accident.
for tool in sh sed mkdir rmdir rm mv cat chmod tr sha256sum shasum cp sleep find touch; do
    path=$(command -v "$tool") && ln -s "$path" "$work/system/$tool"
done

# A stand-in for the program of one platform, which says what it was called with.
program() {
    cat <<END
#!/bin/sh
[ "\$1" = --version ] && { echo "session-recall $2"; exit; }
[ "\$1" = warm ] && { echo warm >"$work/warmed"; exit; }
echo "$1: \$*"
END
}
publish() {
    for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu x86_64-apple-darwin \
        aarch64-apple-darwin x86_64-pc-windows-gnu.exe; do
        program "$target" "$version" >"$work/server/session-recall-$target"
    done
    sums
}
sums() {
    (cd "$work/server" && { sha256sum -- * 2>/dev/null || shasum -a 256 -- *; }) >"$plugin/checksums.txt"
}

cat >"$work/tools/curl" <<END
#!/bin/sh
for argument; do case \$argument in https://*) url=\$argument ;; esac; done
while [ \$# -gt 0 ]; do [ "\$1" = --output ] && output=\$2; shift; done
echo "\$url" >>"$work/urls"
[ -e "$work/offline" ] && exit 6
[ -e "$work/slow" ] && sleep 2
cp "$work/server/\${url##*/}" "\$output"
END
cat >"$work/cargo" <<END
#!/bin/sh
pwd >>"$work/built-in"
while [ \$# -gt 0 ]; do [ "\$1" = --target-dir ] && folder=\$2; shift; done
[ -e "$work/target-is-set" ] && folder=\$folder/some-target
mkdir -p "\$folder/release"
for suffix in "" .exe; do
    cp "$work/built" "\$folder/release/session-recall\$suffix"
done
END
program built "$version" >"$work/built"
chmod +x "$work/built"
chmod +x "$work/tools/curl" "$work/cargo"
cp "$work/cargo" "$work/tools/cargo"

# Whether nothing is there of a preparation, under way or interrupted.
is_clean() {
    [ ! -e "$cache/preparing" ] && [ ! -e "$cache/clearing" ] &&
        [ -z "$(find "$cache" -name 'work.*' 2>/dev/null)" ]
}

# on <system> <processor>: what `uname` answers, and nothing prepared yet
on() {
    rm -rf "$work/cache" "$work/urls" "$work/warmed" "$work/built-in"
    now_on "$1" "$2"
}
# The same, but with what is there.
now_on() {
    printf '#!/bin/sh\n[ "$1" = -s ] && echo "%s" || echo "%s"\n' "$1" "$2" >"$work/tools/uname"
    chmod +x "$work/tools/uname"
}
start() {
    $exec env -i HOME="$work/home" XDG_CACHE_HOME="$work/cache" ${FROM_SOURCE:+SESSION_RECALL_FROM_SOURCE=1} \
        ${PROCESSOR:+HOSTTYPE=$PROCESSOR} \
        CLAUDE_PLUGIN_OPTION_AUTOMATIC="${CLAUDE_PLUGIN_OPTION_AUTOMATIC:-true}" \
        PATH="${ONLY:-$work/tools:$work/system}" "$plugin/bin/session-recall" "$@"
}
exec=
run() {
    output=$(start "$@" 2>&1)
    code=$?
}
# Waits up to 20 seconds for something to be true.
until_true() {
    tries=0
    while ! eval "$1" && [ $tries -lt 20 ]; do
        sleep 1
        tries=$((tries + 1))
    done
}
downloads() {
    if [ -e "$work/urls" ]; then grep -c . "$work/urls"; else echo 0; fi
}

checks=0
failed=0
check() {
    checks=$((checks + 1))
    if ! eval "$2"; then
        failed=$((failed + 1))
        echo "FAILED: $1 [exit $code] $output"
    fi
}
says() { case $output in *"$1"*) return 0 ;; *) return 1 ;; esac; }

publish
for case in "Linux x86_64 x86_64-unknown-linux-gnu" "Linux aarch64 aarch64-unknown-linux-gnu" \
    "Darwin arm64 aarch64-apple-darwin" "Darwin x86_64 x86_64-apple-darwin" \
    "MINGW64_NT-10.0-22631 x86_64 x86_64-pc-windows-gnu.exe"; do
    system=${case%% *}
    target=${case##* }
    processor=${case#* }
    processor=${processor%% *}
    on "$system" "$processor"
    run hello "a b"
    check "$system $processor gets its program and all arguments" 'says "$target: hello a b"'
    check "$system $processor downloads from the release" \
        'grep -q "/releases/download/v$version/session-recall-$target\$" "$work/urls"'
done
check "on Windows the program keeps its ending" '[ -x "$cache/session-recall.exe" ]'

on Linux x86_64
run first
rm "$work/urls"
run second
check "later runs download nothing" 'says "gnu: second" && [ ! -e "$work/urls" ]'
# Not in front of the function: in the sh of a Mac it would stay set after it.
ONLY="$work/none"
run third
ONLY=
check "later runs start no other program" 'says "gnu: third"'

PROCESSOR=x86_64
on Darwin x86_64
run hello
now_on Darwin arm64
PROCESSOR=arm64
run hello
check "a home folder that moved to another processor gets its program" 'says "aarch64-apple-darwin: hello"'
PROCESSOR=

on FreeBSD amd64
run hello
check "an unknown system builds" 'says "built: hello"'
on Linux x86_64
FROM_SOURCE=1
run hello
FROM_SOURCE=
check "it can be told to build" 'says "built: hello" && [ ! -e "$work/urls" ]'
check "it builds in its own folder, not in the project" \
    '[ "$(cat "$work/built-in")" = "$(cd "$plugin" && pwd -P)" ]'
touch "$work/target-is-set"
on Linux x86_64
FROM_SOURCE=1
run hello
FROM_SOURCE=
check "a target set for all projects does not matter" 'says "built: hello"'
rm "$work/target-is-set"

touch "$work/offline"
on Linux x86_64
run hello
check "without a network it says so and builds" 'says "the download failed" && says "built: hello"'
rm "$work/tools/cargo"
on Linux x86_64
run hello
check "without a network and Rust it explains" '[ $code = 1 ] && says "needs Rust"'
check "nothing is left behind" \
    'is_clean && [ ! -e "$cache/session-recall" ]'

# What does not work must not be tried again with every message.
on Linux x86_64
run hook
check "the hook never fails" '[ $code = 0 ] && [ -z "$output" ]'
until_true '[ -e "$cache/failed" ]'
run hook
check "the user is told that it does not work" '[ $code = 0 ] && says "{\"systemMessage\":\"session-recall could"'
for message in 1 2 3; do run hook; done
sleep 1
check "but only once, and it is not tried again" '[ -z "$output" ] && [ "$(downloads)" = 1 ]'
run hello
check "a command still tries, and explains" '[ $code = 1 ] && says "needs Rust" && [ "$(downloads)" = 2 ]'
touch -t 202001010000 "$cache/told"
run hook
until_true '[ "$(downloads)" = 3 ]'
check "the next day it is tried again" '[ "$(downloads)" = 3 ]'
until_true '[ ! -e "$cache/preparing" ]'
run hook
check "without telling the user a second time" '[ -z "$output" ]'
cp "$work/cargo" "$work/tools/cargo"
rm "$work/offline"

# On a Mac as well, where `find` counts a day that has begun as a whole one.
cat >"$work/tools/find" <<END
#!/bin/sh
left=\$#
while [ \$left -gt 0 ]; do
    case \$1 in
        -mtime) set -- "\$@" -mmin "+\$((\${2#+} * 1440))" && shift 2 && left=\$((left - 2)) ;;
        *) set -- "\$@" "\$1" && shift && left=\$((left - 1)) ;;
    esac
done
exec "$work/system/find" "\$@"
END
chmod +x "$work/tools/find"
touch "$work/offline"
rm "$work/tools/cargo"
on Darwin arm64
run hook
until_true '[ -e "$cache/failed" ]'
run hook
minutes_ago=$(date -d '3 minutes ago' +%Y%m%d%H%M 2>/dev/null || date -v-3M +%Y%m%d%H%M)
touch -t "$minutes_ago" "$cache/told"
for message in 1 2 3; do run hook; done
sleep 1
check "on a Mac it is not tried again after minutes either" '[ "$(downloads)" = 1 ]'
touch -t 202001010000 "$cache/told"
run hook
until_true '[ "$(downloads)" = 2 ]'
check "but the next day it is" '[ "$(downloads)" = 2 ]'
until_true '[ ! -e "$cache/preparing" ]'
rm "$work/tools/find" "$work/offline"
cp "$work/cargo" "$work/tools/cargo"

echo "echo changed" >>"$work/server/session-recall-x86_64-unknown-linux-gnu"
on Linux x86_64
run hello
check "a changed file is not used" 'says "does not match its checksum" && says "built: hello"'
program other 9.9.9 >"$work/server/session-recall-x86_64-unknown-linux-gnu"
sums
on Linux x86_64
run hello
check "another version is not used" 'says "does not run on this computer" && says "built: hello"'
echo "not a program" >"$work/server/session-recall-aarch64-apple-darwin"
sums
on Darwin arm64
run hello
check "a file that does not run is not used" 'says "built: hello"'
rm "$plugin/checksums.txt"
on Linux aarch64
run hello
check "without checksums nothing is downloaded" 'says "built: hello" && [ ! -e "$work/urls" ]'
publish

# The hook must not keep a message waiting for a download, and messages can
# follow each other quickly.
touch "$work/slow"
on Linux x86_64
for message in 1 2 3 4 5; do run hook; done
check "the hook does not wait for the program" '[ $code = 0 ] && [ -z "$output" ] && [ ! -e "$cache/session-recall" ]'
run hello
check "a command waits for what is under way" 'says "waiting for it" && says "gnu: hello"'
check "five messages and a command download once" '[ "$(downloads)" = 1 ]'
until_true '[ -e "$work/warmed" ]'
check "the index is made as well" '[ -e "$work/warmed" ]'
run hook
check "the next message gets an answer" 'says "gnu: hook"'

on Linux x86_64
# In place of the shell that starts it, so that it is the one that gets the signal.
exec=exec
start hello >/dev/null 2>&1 &
exec=
sleep 1
kill -TERM $!
wait $! 2>/dev/null
check "an interrupted preparation cleans up" '[ -d "$cache" ] && is_clean'
rm "$work/slow"

on Linux x86_64
mkdir -p "$cache/work.1/build"
echo 1 >"$cache/preparing"
run hook
sleep 1
check "a preparation under way is left alone" '[ -d "$cache/work.1/build" ] && [ "$(downloads)" = 0 ]'
touch -t 202001010000 "$cache/preparing"
run hello
check "one that was killed long ago is not" 'says "gnu: hello"'
check "and what it left is gone" is_clean

on Linux x86_64
mkdir -p "$cache"
touch -t 202001010000 "$cache/preparing" "$cache/clearing"
run hello
check "nor one that was killed while clearing up" \
    'says "gnu: hello" && is_clean'

# One that sleeps for an hour, with the computer, is taken for gone. When it wakes
# up, both have to come to an end without getting in each other's way.
on Linux x86_64
touch "$work/slow"
start "from the sleeper" >"$work/out1" 2>&1 &
until_true '[ -e "$cache/preparing" ]'
touch -t 202001010000 "$cache/preparing"
run hello
check "one that seems gone is replaced" 'says "gnu: hello"'
wait
rm "$work/slow"
check "and still gets the program when it wakes up" 'grep -q "gnu: from the sleeper" "$work/out1" && is_clean'

# Several at once find what an old one left. Each has to get the program, from one download.
on Linux x86_64
touch "$work/slow"
mkdir -p "$cache"
touch -t 202001010000 "$cache/preparing"
for session in 1 2 3 4; do start "from $session" >"$work/out$session" 2>&1 & done
wait
rm "$work/slow"
check "four at once clear it up together" \
    '[ "$(grep -l "gnu: from" "$work"/out? | grep -c .)" = 4 ] && [ "$(downloads)" = 1 ]'

on Linux x86_64
for off in 0 No off false; do
    export CLAUDE_PLUGIN_OPTION_AUTOMATIC=$off
    run hook
done
sleep 1
check "when turned off, nothing is prepared by itself" '[ -z "$output" ] && [ "$(downloads)" = 0 ]'
run hello
check "but a command still gets the program" 'says "gnu: hello"'
unset CLAUDE_PLUGIN_OPTION_AUTOMATIC

on Linux x86_64
echo "a file, where the folder should be" >"$work/cache"
run hello
check "where nothing can be written it stops" '[ $code = 1 ] && [ "$(downloads)" = 0 ]'
run hook
check "and the hook still does not fail" '[ $code = 0 ]'

# The same for a folder that belongs to someone else. Nobody is waited for then.
on Linux x86_64
mkdir -p "$cache"
chmod 555 "$cache"
if [ ! -w "$cache" ]; then
    run hello
    check "nor is somebody waited for there" \
        '[ $code = 1 ] && says "nothing can be written" && ! says "waiting for it"'
    run hook
    check "and the hook does not fail there either" '[ $code = 0 ] && [ -z "$output" ]'
    # What it does in the background must not get into the next check.
    sleep 1
fi
chmod 755 "$cache"

# Git Bash makes a copy in place of a link, and one of these would have no end.
if [ -e /dev/full ] && [ -L "$work/system/sh" ]; then
    # A full disk: the file can be made, but nothing be written to it.
    on Linux x86_64
    mkdir -p "$cache"
    ln -s /dev/full "$cache/preparing"
    run hello
    check "on a full disk it stops, and leaves no lock" \
        '[ $code = 1 ] && says "nothing can be written" && is_clean && [ ! -L "$cache/preparing" ]'

    # Whatever has become of the lock in the meantime, reading it has to end.
    touch "$work/slow"
    on Linux x86_64
    (ulimit -t 5 && start hello) >/dev/null 2>&1 &
    sleep 1
    ln -sf /dev/full "$cache/preparing"
    wait $!
    code=$?
    output=
    check "a lock that has no end is not read" '[ $code = 0 ] && [ -x "$cache/session-recall" ]'
    rm "$work/slow"
fi

echo "$checks checks, $failed failed"
[ "$failed" = 0 ]
