<?php
// 2 million method calls that read and write a property.
class ValueCounter
{
    private int $count_value = 0;

    public function addValue(int $added_value): static
    {
        $this->count_value += $added_value;
        return $this;
    }

    public function getCount(): int
    {
        return $this->count_value;
    }
}

$value_counter = new ValueCounter();
for ($round_index = 0; $round_index < 2000000; $round_index++) {
    $value_counter->addValue($round_index);
}
echo $value_counter->getCount(), "\n";
