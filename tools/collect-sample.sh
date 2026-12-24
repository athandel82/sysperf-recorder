#!/bin/sh
# Saves what sysperf-recorder reads from a device into a new folder, as a sample for its tests:
#   sh collect-sample.sh <new folder>
# It changes nothing else on the device. Letters and digits of process, file and user names are
# replaced before anything is saved, and no command line is.
set -u
LC_ALL=C
export LC_ALL
umask 077
PROCESSES=3
MAPPINGS=40
# Only a test sets it, to read a made-up device.
root=${SYSPERF_ROOT:-}

if [ $# -ne 1 ]; then
    echo "usage: sh collect-sample.sh <new folder>" >&2
    exit 2
fi
dir=$1

STAT_MASK='
h
s/^.*) \([A-Za-z]\( -\{0,1\}[0-9]\{1,\}\)\{20,\}\)$/ \1/
t split
s/.*//
:split
x
s/) [A-Za-z]\( -\{0,1\}[0-9]\{1,\}\)\{20,\}$/)/
s/[A-Za-z]/x/g
s/[^ -~]/x/g
/^[0-9]\{1,\} (/!s/[0-9]/0/g
:digit
s/^\([0-9]\{1,\} (.*\)[1-9]/\10/
t digit
G
s/\n//'

SMAPS_MASK='
/^[A-Za-z_]\{1,\}: *[0-9]\{1,\}\( kB\)\{0,1\}$/b
/^VmFlags:\( [a-z?][a-z?]\)* *$/b
/^[0-9a-f]\{1,\}-[0-9a-f]\{1,\} [-rwxsp]\{4\} [0-9a-f]\{1,\} [0-9a-f]\{1,\}:[0-9a-f]\{1,\} [0-9]\{1,\}/!{
s/[A-Za-z]/x/g
s/[0-9]/0/g
b
}
h
s/^\([^ ]\{1,\} \{1,\}\)\{4\}[^ ]\{1,\} *//
/^$/b join
/^\[heap]$/b join
/^\[stack]$/b join
/^\[stack:[0-9]*]$/b join
/^\[vdso]$/b join
/^\[vvar]$/b join
/^\[vvar_vclock]$/b join
/^\[vsyscall]$/b join
/^\[vectors]$/b join
/^\[sigpage]$/b join
/^\[uprobes]$/b join
s/[A-Za-z]/x/g
s/[0-9]/0/g
s/[^ -~]/x/g
s/^\[xxxx:/[anon:/
s/^\[xxxx_xxxxx:/[anon_shmem:/
s/ (xxxxxxx)$/ (deleted)/
:join
x
s/^\(\([^ ]\{1,\} \{1,\}\)\{4\}[^ ]\{1,\} *\).*$/\1/
G
s/\n//'

FIRST_MAPPINGS="/^[0-9a-f]\\{1,\\}-[0-9a-f]\\{1,\\} /{
x
s/\$/x/
/^x\\{$((MAPPINGS + 1))\\}\$/q
x
}
p"

# Whether the line $1 holds no word but those of $2.
only_words() {
    IFS=' :,.%()/+-0123456789'
    set -f
    for word in $1; do
        # Two separators in a row give an empty word.
        case "  $2 " in
        *" $word "*) ;;
        *)
            set +f
            unset IFS
            return 1
            ;;
        esac
    done
    set +f
    unset IFS
}
SUMMARY_WORDS='top up day days min user users load average Load Tasks Threads total running sleeping stopped zombie
 Cpu CPU s us sy ni id wa hi si st usr sys nic idle io irq sirq
 Mem Swap KiB MiB GiB TiB K M G T k m g t used free shrd buff buffers cached cache avail'
SUMMARY_WORDS=$(echo $SUMMARY_WORDS)
HEADER_WORDS='PID PPID USER STAT VSZ CPU PR NI VIRT RES SHR S MEM TIME COMMAND'

# The row $line of a process up to the column COMMAND, its user name as x.
print_row() {
    row=$(printf "%.${width}s." "$line")
    row=${row%.}
    # A word that the cut goes through is no whole column.
    case $row in *' ' | '') ;; *) row="${row% *} " ;; esac
    rest=$row
    for column in $columns; do
        rest=${rest#"${rest%%[! ]*}"}
        word=${rest%%[ ]*}
        # Two wide numbers can stand without a space between them.
        case $column$word in PPID*[!0-9]*) [ -z "${word##*[!0-9]*}" ] && break ;; esac
        rest=${rest#"$word"}
    done
    rest=${rest#"${rest%%[! ]*}"}
    word=${rest%%[ ]*}
    before=${row%"$rest"}
    after=${rest#"$word"}
    case $word in
    *[!0-9]*)
        hidden=
        while [ -n "$word" ]; do
            word=${word#?}
            hidden=x$hidden
        done
        word=$hidden
        ;;
    esac
    printf '%s%s%sx\n' "$before" "$word" "$after"
}

# Prints the lines of `top` that are known, with names masked, and `x` for every other line.
mask_top() {
    width=0
    columns=PID
    in_rows=
    while IFS= read -r line; do
        start=${line#"${line%%[! ]*}"}
        # First: whatever a row holds, it is cut.
        case $start in
        [0-9]*)
            print_row
            continue
            ;;
        '')
            echo
            continue
            ;;
        'top - '[0-9]* | 'Mem: '[0-9]*)
            if only_words "$line" "$SUMMARY_WORDS"; then
                in_rows=
                width=0
                printf '%s\n' "$line"
                continue
            fi
            ;;
        esac
        if [ -z "$in_rows" ]; then
            case $start in
            PID*COMMAND)
                before=${line%COMMAND}
                if [ ${#before} -le 80 ] && only_words "$line" "$HEADER_WORDS"; then
                    in_rows=yes
                    width=${#before}
                    case $line in *' PPID '*) columns='PID PPID' ;; *) columns=PID ;; esac
                    printf '%s\n' "$line"
                    continue
                fi
                ;;
            Tasks:* | Threads:* | %Cpu* | Cpu* | CPU* | [KMGT]iB\ * | Mem:* | Swap:* | 'Load average:'*)
                if only_words "$line" "$SUMMARY_WORDS"; then
                    printf '%s\n' "$line"
                    continue
                fi
                ;;
            esac
        fi
        echo x
    done | sed '/^ *[0-9]/{
s/[A-Za-z]/x/g
s/[^ -~]/x/g
}'
}

# Nothing may be saved unmasked because this device's sed is different.
check() {
    [ "$2" = "$3" ] && return
    echo "collect-sample.sh: the sed of this device cannot mask names ($1); nothing was saved" >&2
    exit 1
}
fields='1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1'
check name "$(printf '%s\n' "7 (My App9) S $fields" | sed "$STAT_MASK")" "7 (xx xxx0) S $fields"
check path "$(echo '1f-2f r-xp 0 08:02 12   /opt/App9/a b.so (deleted)' | sed "$SMAPS_MASK")" \
    '1f-2f r-xp 0 08:02 12   /xxx/xxx0/x x.xx (deleted)'
check heap "$(echo '1f-2f rw-p 0 00:00 0   [heap]' | sed "$SMAPS_MASK")" '1f-2f rw-p 0 00:00 0   [heap]'
check top "$(printf ' PID USER  %%CPU COMMAND\n   7 joe4   1.0 9 app --password=5\n' | mask_top)" \
    "$(printf ' PID USER  %%CPU COMMAND\n   7 xxxx   1.0 x')"

# `top` ignores a HOME that is not absolute.
case $dir in /*) ;; *) dir=$PWD/$dir ;; esac
mkdir "$dir" || exit 1
failed() {
    echo "failed: $1" >>"$dir/about.txt"
}
{
    echo "kernel: $(uname -srm)"
    tools=$(HOME=$dir XDG_CONFIG_HOME=$dir top -V </dev/null 2>&1 | sed -n 's/.*\(BusyBox v[0-9.]*\).*/\1/p
s/.*\(procps[-a-z]* [a-z ]*[0-9.]*\).*/\1/p' | sed 1q)
    echo "tools: ${tools:-unknown}"
    if [ "$(id -u)" = 0 ]; then echo 'user: root'; else echo 'user: not root'; fi
} >"$dir/about.txt"

round() {
    at=$dir/$1
    mkdir "$at" "$at/etc" "$at/proc"
    if [ -r "$root/etc/issue" ]; then
        sed 's/[A-Za-z]/x/g;s/[0-9]/0/g;s/[^ -~]/x/g' "$root/etc/issue" >"$at/etc/issue"
    fi
    cat "$root/proc/uptime" >"$at/proc/uptime" || failed uptime
    grep '^cpu' "$root/proc/stat" >"$at/proc/stat" || failed stat
    cat "$root/proc/meminfo" >"$at/proc/meminfo" || failed meminfo
    for process in "$root"/proc/[0-9]*; do
        pid=${process##*/}
        stat=$(sed "$STAT_MASK" "$process/stat" 2>/dev/null) || continue
        [ -n "$stat" ] || continue
        mkdir "$at/proc/$pid"
        printf '%s\n' "$stat" >"$at/proc/$pid/stat"
    done
    for pid in $2; do
        [ -d "$at/proc/$pid" ] || continue
        sed -n "$FIRST_MAPPINGS" "$root/proc/$pid/smaps" 2>/dev/null | sed "$SMAPS_MASK" >"$at/proc/$pid/smaps"
        [ -s "$at/proc/$pid/smaps" ] || rm "$at/proc/$pid/smaps"
    done
}

# The first processes whose memory can be read, the same in both rounds.
chosen=
count=0
for process in "$root"/proc/[0-9]*; do
    [ $count -lt $PROCESSES ] || break
    if read -r _ 2>/dev/null <"$process/smaps"; then
        chosen="$chosen ${process##*/}"
        count=$((count + 1))
    fi
done

round 1 "$chosen"
# The new folder as HOME: a user's own settings of `top` could show other columns.
{ HOME=$dir XDG_CONFIG_HOME=$dir top -b -n 2 -d 3 </dev/null 2>/dev/null || failed top; } | mask_top >"$dir/top.txt"
[ -s "$dir/top.txt" ] || sleep 3
# procps makes its settings folder in that HOME.
rm -rf "$dir/procps"
round 2 "$chosen"
echo "Saved in $dir. Read it before you pass it on."
