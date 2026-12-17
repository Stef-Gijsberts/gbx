# Bash completion for gbx.                      -*- shell-script -*-
# SPDX-License-Identifier: MIT

_gbx()
{
    local cur=${COMP_WORDS[COMP_CWORD]}
    if ((COMP_CWORD == 1)); then
        mapfile -t COMPREPLY < <(compgen -W "app ui terminal daemon diagnose version help --no-open" -- "$cur")
    elif ((COMP_CWORD == 2)) && [[ ${COMP_WORDS[1]} == daemon ]]; then
        mapfile -t COMPREPLY < <(compgen -W "status stop run" -- "$cur")
    fi
}
complete -o dirnames -F _gbx gbx
