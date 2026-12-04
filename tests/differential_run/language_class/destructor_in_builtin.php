<?php
// Destructors run inside the built-in function that releases the last
// handle, before it goes on, as in PHP.
class WatchingItem
{
    public static ?SplFixedArray $watchedArray = null;

    public function __construct(public string $itemName)
    {
    }

    public function __destruct()
    {
        $sizeText = self::$watchedArray === null ? 'none' : self::$watchedArray->getSize();
        echo "destruct {$this->itemName}, size {$sizeText}\n";
    }
}

$fixedArray = new SplFixedArray(4);
WatchingItem::$watchedArray = $fixedArray;
for ($itemIndex = 0; $itemIndex < 4; $itemIndex++) {
    $fixedArray[$itemIndex] = new WatchingItem("item $itemIndex");
}
echo "shrink\n";
$fixedArray->setSize(2);
echo "size now ", $fixedArray->getSize(), "\n";
echo "clear\n";
$fixedArray->setSize(0);
echo "size now ", $fixedArray->getSize(), "\n";

// A destructor that resizes during the clear: the last size asked wins.
class ResizingItem
{
    public function __construct(public SplFixedArray $ownerArray, public int $wantedSize)
    {
    }

    public function __destruct()
    {
        echo "resize to {$this->wantedSize}\n";
        $this->ownerArray->setSize($this->wantedSize);
    }
}

$ownerArray = new SplFixedArray(3);
$ownerArray[0] = new ResizingItem($ownerArray, 6);
$ownerArray[1] = new ResizingItem($ownerArray, 5);
$ownerArray[2] = 'tail';
$ownerArray->setSize(0);
echo "size after clear ", $ownerArray->getSize(), "\n";

// offsetSet() and offsetUnset() release the old element at once.
$ownerArray[0] = new WatchingItem('replaced');
WatchingItem::$watchedArray = $ownerArray;
$ownerArray->offsetSet(0, 'plain');
echo "after offsetSet\n";
$ownerArray[1] = new WatchingItem('unset');
$ownerArray->offsetUnset(1);
echo "after offsetUnset\n";
WatchingItem::$watchedArray = null;
echo "done\n";
