#!/bin/sh
# Fetches the two reference sites `nphp check` is tried on (epic 34,
# story 2) into target/sites (not kept in the repository), WordPress
# 7.1.5 and a Laravel 13 application with its packages, none of those used
# only for development. Run from the repository's root:
#
#   sh comparison/site_check/fetch_sites.sh
#
# It needs curl, and composer (with any PHP) for Laravel's packages, whose
# versions are in comparison/site_check/laravel/composer.lock. None of
# their code is run: no script and no plugin of a package. The files must
# have the pinned checksum: a SHA-256 of every file's SHA-256 and path, in
# byte order. Exits with 1 at the first wrong thing; does nothing when the
# sites are already there and right.
set -eu

WORDPRESS_VERSION=7.1.5
WORDPRESS_CHECKSUM=301ac5e7d9e1a92ce600fd306d895eee18e82b3196f8b4f821d137e92f95066b
WORDPRESS_URL=https://codeload.github.com/WordPress/WordPress/tar.gz/refs/tags/$WORDPRESS_VERSION
# laravel/laravel v13.11.0.
LARAVEL_COMMIT=06d016a364a37430eec9cbc52209adce3d7667ce
LARAVEL_CHECKSUM=8b02b8ce3b854acc157e85e76f791ae1b8fb1fa147610c5badcb0b394246ac08
LARAVEL_URL=https://codeload.github.com/laravel/laravel/tar.gz/$LARAVEL_COMMIT

script_folder=$(cd "$(dirname "$0")" && pwd)
target_folder=target/sites
work_folder=target/sites-fetching

fail_fetch() {
    echo "fetch_sites.sh: $1" >&2
    exit 1
}

# The checksum of the files below a folder.
count_checksum() {
    (cd "$1" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d ' ' -f 1)
}

# Fetches the archive of a URL into a new folder.
fetch_archive() {
    mkdir -p "$2"
    curl --silent --show-error --fail --location --retry 3 --output "$2.tar.gz" "$1" ||
        fail_fetch "can't fetch $1"
    tar -xzf "$2.tar.gz" -C "$2" --strip-components=1
}

check_site() {
    site_checksum=$(count_checksum "$work_folder/$1")
    [ "$site_checksum" = "$2" ] ||
        fail_fetch "the checksum of $1's files is $site_checksum, not $2"
}

# A new pin fetches the sites again.
pinned_checksums="$WORDPRESS_CHECKSUM $LARAVEL_CHECKSUM"
if [ -f "$target_folder/.checked" ] && [ "$(cat "$target_folder/.checked")" = "$pinned_checksums" ]; then
    echo "the sites are in $target_folder"
    exit 0
fi
rm -rf "$work_folder" "$target_folder"

fetch_archive "$WORDPRESS_URL" "$work_folder/wordpress"
check_site wordpress "$WORDPRESS_CHECKSUM"

fetch_archive "$LARAVEL_URL" "$work_folder/laravel"
cp "$script_folder/laravel/composer.json" "$script_folder/laravel/composer.lock" "$work_folder/laravel/"
COMPOSER_ALLOW_SUPERUSER=1 composer install --working-dir="$work_folder/laravel" \
    --no-dev --no-scripts --no-plugins --no-autoloader --no-interaction --no-progress \
    --prefer-dist --ignore-platform-reqs --quiet ||
    fail_fetch "composer can't install Laravel's packages"
# What composer writes itself changes with its version.
rm -rf "$work_folder/laravel/vendor/composer" "$work_folder/laravel/vendor/bin" \
    "$work_folder/laravel/vendor/autoload.php"
check_site laravel "$LARAVEL_CHECKSUM"

rm "$work_folder/wordpress.tar.gz" "$work_folder/laravel.tar.gz"
echo "$pinned_checksums" > "$work_folder/.checked"
mv "$work_folder" "$target_folder"
echo "the sites are in $target_folder"
