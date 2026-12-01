<?php

namespace App\Jobs;

use App\Models\Visit;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;

/** Checklist L14: a queued job that succeeds. */
class RecordVisit implements ShouldQueue
{
    use Queueable;

    public function __construct(public string $label) {}

    public function handle(): void
    {
        Visit::create(['label' => $this->label]);
    }
}
