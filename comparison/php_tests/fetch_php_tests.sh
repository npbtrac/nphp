#!/bin/sh
# Fetches PHP's own tests (epic 17, story 1): the test folders of
# php-src's core at the tag of PHP 8.5.13, into
# target/php-tests/php-8.5.13 (not kept in the repository). Run from the
# repository's root:
#
#   sh comparison/php_tests/fetch_php_tests.sh [php-src clone]
#
# With a clone of php-src that has the tag (any clone, partial ones
# included), the files come from it and nothing is downloaded. Without
# one, the tag's commit is fetched from GitHub. Either way the tag must be
# the pinned commit, and the files the pinned checksum: a SHA-256 of every
# file's SHA-256 and path, in byte order. The tests of the extensions named
# in comparison/php_tests/extension_tests.txt come after, each with a
# checksum of its own there. Exits with 1 at the first wrong thing; does
# nothing for a folder that is already there and right.
set -eu

PHP_TAG_NAME=php-8.5.13
PHP_TAG_COMMIT=46bcb661df53d9ded93fef239e15707bf7cea2e9
TEST_FILES_CHECKSUM=e4c7a2906345df5830a430507567c1fdc987590d8b78ed6e2bc9d11a215510c5
PHP_SOURCE_URL=https://github.com/php/php-src.git
# The core of the plan (#127): the language, PHP's own folder of tests,
# and the extensions epics 16 to 32 bring.
TEST_FOLDER_ITEMS="Zend/tests tests ext/standard/tests ext/spl/tests
ext/reflection/tests ext/pcre/tests ext/date/tests ext/json/tests
ext/hash/tests ext/random/tests ext/uri/tests ext/opcache/tests"

target_folder=target/php-tests/$PHP_TAG_NAME

fail_fetch() {
    echo "fetch_php_tests.sh: $1" >&2
    exit 1
}

# The checksum of the files below a folder.
count_checksum() {
    (cd "$1" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d ' ' -f 1)
}

# The lines "<name> <checksum>" of the extensions whose tests aren't there.
list_missing_extensions() {
    while read -r extension_name extension_checksum; do
        case $extension_name in '' | '#'*) continue ;; esac
        grep -qsx "$extension_checksum" "$target_folder/.checked-$extension_name" ||
            echo "$extension_name $extension_checksum"
    done < comparison/php_tests/extension_tests.txt
}

if [ -f "$target_folder/.checked" ] && [ -z "$(list_missing_extensions)" ]; then
    echo "PHP's tests are in $target_folder"
    exit 0
fi

work_folder=target/php-tests/fetching
rm -rf "$work_folder"
mkdir -p "$work_folder/files"

if [ $# -ge 1 ]; then
    source_clone=$1
else
    source_clone=$work_folder/php-src
    git init --quiet "$source_clone"
    git -C "$source_clone" fetch --quiet --depth 1 "$PHP_SOURCE_URL" "refs/tags/$PHP_TAG_NAME:refs/tags/$PHP_TAG_NAME" ||
        fail_fetch "can't fetch $PHP_TAG_NAME from $PHP_SOURCE_URL"
fi

tag_commit=$(git -C "$source_clone" rev-parse "$PHP_TAG_NAME^{commit}") ||
    fail_fetch "$source_clone has no tag $PHP_TAG_NAME"
[ "$tag_commit" = "$PHP_TAG_COMMIT" ] ||
    fail_fetch "$PHP_TAG_NAME is commit $tag_commit, not $PHP_TAG_COMMIT"

if [ ! -f "$target_folder/.checked" ]; then
    rm -rf "$target_folder"
    # shellcheck disable=SC2086 # the folders are words
    git -C "$source_clone" archive --format=tar "$PHP_TAG_COMMIT" -- $TEST_FOLDER_ITEMS |
        tar -x -C "$work_folder/files"
    files_checksum=$(count_checksum "$work_folder/files")
    [ "$files_checksum" = "$TEST_FILES_CHECKSUM" ] ||
        fail_fetch "the files' checksum is $files_checksum, not $TEST_FILES_CHECKSUM"
    mv "$work_folder/files" "$target_folder"
    echo "$TEST_FILES_CHECKSUM" > "$target_folder/.checked"
fi

list_missing_extensions > "$work_folder/missing"
while read -r extension_name extension_checksum; do
    extension_folder=$work_folder/$extension_name
    mkdir -p "$extension_folder"
    git -C "$source_clone" archive --format=tar "$PHP_TAG_COMMIT" -- "ext/$extension_name/tests" < /dev/null |
        tar -x -C "$extension_folder"
    files_checksum=$(count_checksum "$extension_folder")
    [ "$files_checksum" = "$extension_checksum" ] ||
        fail_fetch "the checksum of ext/$extension_name/tests is $files_checksum, not $extension_checksum"
    rm -rf "$target_folder/ext/$extension_name"
    mv "$extension_folder/ext/$extension_name" "$target_folder/ext/$extension_name"
    echo "$extension_checksum" > "$target_folder/.checked-$extension_name"
done < "$work_folder/missing"

rm -rf "$work_folder"
echo "PHP's tests are in $target_folder ($(find "$target_folder" -name '*.phpt' | wc -l) tests)"
