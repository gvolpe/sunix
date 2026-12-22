#!/bin/sh
if [ "$SUNIX_TEST_MODE" = diff_fail ]; then
  printf 'deliberate diff failure\n' >&2
  exit 8
fi
printf '%s\n' "$SUNIX_TEST_DIFF"
