<?php
// `Class::$$name` and `Class::${expr}`: a static property whose name is
// computed when the code runs (WordPress's tests read fixtures this way).
class Fixture
{
    public static $post_id = 11;
    public static $term_id = 22;
    public static int $typedCount;
    protected static $hiddenValue = 'hidden';

    public static function readNamed(string $kind)
    {
        return self::${$kind . '_id'};
    }

    public static function readLate(string $propertyName)
    {
        return static::$$propertyName;
    }

    public static function readHidden()
    {
        $propertyName = 'hiddenValue';
        return self::$$propertyName;
    }
}

class ChildFixture extends Fixture
{
    public static $post_id = 33;
}

class PropertyLabel
{
    public function __toString(): string
    {
        return 'term_id';
    }
}

$propertyName = 'post_id';
var_dump(Fixture::$$propertyName, Fixture::${'term' . '_id'});
var_dump(Fixture::readNamed('post'), Fixture::readNamed('term'));
var_dump(Fixture::readLate('post_id'), ChildFixture::readLate('post_id'));
var_dump(Fixture::readHidden());
var_dump(Fixture::${new PropertyLabel()});
$className = 'ChildFixture';
var_dump($className::$$propertyName);

$missingName = 'missing_id';
var_dump(isset(Fixture::$$missingName), Fixture::$$missingName ?? 'default');
var_dump(isset(Fixture::$$propertyName));

foreach (['missing_id', 'typedCount', 'hiddenValue'] as $propertyName) {
    try {
        var_dump(Fixture::$$propertyName);
    } catch (Error $thrownError) {
        echo get_class($thrownError), ': ', $thrownError->getMessage(), "\n";
    }
}
