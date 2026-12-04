<?php
// `$this` passed to a by-reference parameter (WordPress's
// WP_Upgrader::init() calls `$this->skin->set_upgrader( $this )`, whose
// parameter is `&$upgrader`): the parameter gets the object.
class SkinHolder
{
    public $ownerObject;

    public function setOwner(&$ownerReference)
    {
        if (is_object($ownerReference)) {
            $this->ownerObject =& $ownerReference;
        }
        $ownerReference = 'replaced';
        echo "owner set\n";
    }
}
class OwnerHolder
{
    public function __construct(public SkinHolder $skinHolder)
    {
    }

    public function attachSkin()
    {
        $this->skinHolder->setOwner($this);
        var_dump($this instanceof OwnerHolder);
    }
}
$ownerHolder = new OwnerHolder(new SkinHolder());
$ownerHolder->attachSkin();
var_dump($ownerHolder->skinHolder->ownerObject);
