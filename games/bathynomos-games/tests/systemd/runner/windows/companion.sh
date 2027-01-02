#!/bin/sh
# Takes a moment to write what it keeps, as a server with a database does, and
# has a name in the console's users, which a database asks for.
trap 'sleep 1; id -un && echo kept > ~/kept; exit' TERM
echo ready
while :; do sleep 0.1; done
