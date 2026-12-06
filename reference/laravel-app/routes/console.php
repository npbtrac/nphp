<?php

use Illuminate\Foundation\Inspiring;
use Illuminate\Support\Facades\Artisan;

Artisan::command('inspire', function () {
    $this->comment(Inspiring::quote());
})->purpose('Display an inspiring quote');

// reference/ref.sh console: a job queued from the command line, then run
// by `artisan queue:work --once`.
Artisan::command('visit:queue {label}', function (string $label) {
    App\Jobs\RecordVisit::dispatch($label)->onConnection('database');
    $this->info("queued: {$label}");
})->purpose('Queue a RecordVisit job on the database queue');

Artisan::command('visit:list', function () {
    foreach (App\Models\Visit::orderBy('id')->pluck('label') as $label) {
        $this->line($label);
    }
})->purpose('List the recorded visits');
