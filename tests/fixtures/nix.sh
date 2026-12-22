#!/bin/sh
printf '%s\n' "$PWD" "$@" > "$SUNIX_TEST_ARGS"
if [ "$SUNIX_TEST_MODE" = cancel ]; then
  sleep 120 &
  printf '%s %s\n' "$$" "$!" > "$SUNIX_TEST_PIDS"
  wait
elif [ "$SUNIX_TEST_MODE" = fail ]; then
  printf 'deliberate build failure\n' >&2
  exit 7
elif [ "$SUNIX_TEST_MODE" = malformed ]; then
  printf 'not a store path\n'
else
  case " $* " in
    *' --dry-run '*) printf '%s\n' "$SUNIX_TEST_PLAN" >&2 ;;
    *) printf 'building fixture\n' >&2; printf '/nix/store/fixture-new\n' ;;
  esac
fi
