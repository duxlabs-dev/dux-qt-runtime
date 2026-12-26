#!/bin/sh
# Stands in for polkit-agent-helper-1: the password is "right".
read -r cookie
printf '%s\n' "PAM_TEXT_INFO Hello $1,\\nwith $cookie"
echo "PAM_PROMPT_ECHO_ON Name: "
read -r name
echo "PAM_PROMPT_ECHO_OFF Password: "
read -r password || exit 1
if [ "$password" = right ]; then
	echo SUCCESS
else
	echo "PAM_ERROR_MSG Not $name's: $password"
	echo FAILURE
fi
