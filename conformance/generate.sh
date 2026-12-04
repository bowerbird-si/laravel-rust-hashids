#!/usr/bin/env sh
# Regenerates conformance/fixtures from vinkla/hashids and hashids/hashids themselves, in two lanes: the math
# backend PHP picks in this PHP (auto, the normative one) and the other backend forced (alt). Run it through
# `scripts/kit parity regenerate`, which uses the PHP image pinned in parity.toml. It needs PHP 8.3 or newer
# with mbstring and a math extension, and Composer. Without the second math extension the alt lane is skipped
# and the output is not normative.
set -eu
cd "$(dirname "$0")/php"
composer install --no-interaction --no-progress --quiet
lanes=../fixtures/.lanes
rm -rf "$lanes"

auto=$(php -r 'echo extension_loaded("gmp") ? "gmp" : (extension_loaded("bcmath") ? "bcmath" : "");')
[ -n "$auto" ] || { echo "PHP has neither the gmp nor the bcmath extension" >&2; exit 1; }
case "$auto" in gmp) alt=bcmath ;; bcmath) alt=gmp ;; esac

HASHIDS_LANE=auto HASHIDS_OUT="$lanes/auto" php lane.php
HASHIDS_LANE=auto HASHIDS_OUT="$lanes/auto" vendor/bin/phpunit --do-not-cache-result

# `-d extension=` loads the other backend when the image has it installed but not enabled.
if php -d extension="$alt.so" -r 'exit(extension_loaded($argv[1]) ? 0 : 1);' "$alt" 2>/dev/null; then
    HASHIDS_LANE=alt HASHIDS_FORCE_MATH="$alt" HASHIDS_OUT="$lanes/alt" php -d extension="$alt.so" lane.php
    HASHIDS_LANE=alt HASHIDS_FORCE_MATH="$alt" HASHIDS_OUT="$lanes/alt" php -d extension="$alt.so" vendor/bin/phpunit --do-not-cache-result
else
    echo "the $alt extension isn't installed: the alternate lane is skipped, so these fixtures are not normative" >&2
fi

php merge.php
