<?php

namespace Tests\Feature;

use App\Jobs\AlwaysFails;
use App\Jobs\RecordVisit;
use Illuminate\Foundation\Testing\RefreshDatabase;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

#[Group('L14')]
class L14QueueTest extends TestCase
{
    use RefreshDatabase;

    private function work(): void
    {
        $this->artisan('queue:work', ['connection' => 'database', '--once' => true])->assertSuccessful();
    }

    public function test_jobs_run_from_the_database_queue(): void
    {
        RecordVisit::dispatch('home')->onConnection('database');
        $this->assertDatabaseCount('jobs', 1);

        $this->work();
        $this->assertDatabaseCount('jobs', 0);
        $this->assertDatabaseHas('visits', ['label' => 'home']);
    }

    public function test_failing_jobs_are_retried_then_recorded(): void
    {
        AlwaysFails::dispatch()->onConnection('database');

        $this->work();
        $this->assertDatabaseCount('jobs', 1);
        $this->assertDatabaseCount('failed_jobs', 0);

        $this->work();
        $this->assertDatabaseCount('jobs', 0);
        $this->assertDatabaseCount('failed_jobs', 1);
        $this->assertStringContainsString('AlwaysFails always fails', \DB::table('failed_jobs')->value('exception'));
    }
}
