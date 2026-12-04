<?php
// gc_collect_cycles() frees garbage cycles and counts what it freed.
$selfObject = new stdClass();
$selfObject->self = $selfObject;
unset($selfObject);
var_dump(gc_collect_cycles());

$selfArray = [];
$selfArray[] = &$selfArray;
unset($selfArray);
var_dump(gc_collect_cycles());

// Two objects and an array in a ring.
$firstNode = new stdClass();
$secondNode = new stdClass();
$firstNode->next = $secondNode;
$secondNode->items = [$firstNode];
unset($firstNode, $secondNode);
var_dump(gc_collect_cycles());
var_dump(new stdClass());

// A value still referenced from outside stays.
$keptNode = new stdClass();
$keptNode->self = $keptNode;
var_dump(gc_collect_cycles());
var_dump(isset($keptNode->self));

// Destructors run first; the second pass frees the objects.
class TreeNode
{
    public array $childItems = [];
    public ?TreeNode $parentNode = null;

    public function __construct(public string $nodeName)
    {
    }

    public function addChild(TreeNode $childNode): void
    {
        $childNode->parentNode = $this;
        $this->childItems[] = $childNode;
    }

    public function __destruct()
    {
        echo "destruct {$this->nodeName}\n";
    }
}

$rootNode = new TreeNode('root');
$rootNode->addChild(new TreeNode('left'));
$rootNode->addChild(new TreeNode('right'));
unset($rootNode);
var_dump(gc_collect_cycles());

// A destructor that keeps its object: it survives the collection.
class SavedNode
{
    public static array $savedItems = [];
    public $selfLink;

    public function __destruct()
    {
        echo "saving\n";
        self::$savedItems[] = $this;
    }
}

$savedNode = new SavedNode();
$savedNode->selfLink = $savedNode;
unset($savedNode);
var_dump(gc_collect_cycles());
var_dump(count(SavedNode::$savedItems));
SavedNode::$savedItems = [];
var_dump(gc_collect_cycles());

// gc_status(), gc_enable() and gc_disable().
$statusItems = gc_status();
var_dump($statusItems['runs'], $statusItems['collected'], $statusItems['threshold']);
var_dump($statusItems['buffer_size'], $statusItems['running']);
gc_disable();
var_dump(gc_enabled(), ini_get('zend.enable_gc'));
gc_enable();
var_dump(gc_enabled(), ini_get('zend.enable_gc'));
ini_set('zend.enable_gc', '0');
var_dump(gc_enabled());
ini_set('zend.enable_gc', '1');

// The automatic collection: 10,000 possible roots start one.
class CycleItem
{
    public $selfLink;

    public function __construct()
    {
        $this->selfLink = $this;
    }
}

for ($itemIndex = 0; $itemIndex < 25000; $itemIndex++) {
    new CycleItem();
}
$statusItems = gc_status();
var_dump($statusItems['runs'] > 0, $statusItems['collected'] > 20000);
echo "done\n";
