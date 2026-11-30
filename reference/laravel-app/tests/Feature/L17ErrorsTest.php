<?php

namespace Tests\Feature;

use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

#[Group('L17')]
class L17ErrorsTest extends TestCase
{
    public function test_exceptions_render_500_and_are_logged(): void
    {
        config(['app.debug' => false]);
        $id = bin2hex(random_bytes(4));

        $this->get("/boom?id={$id}")
            ->assertStatus(500)
            ->assertSeeText('Server Error')
            ->assertDontSeeText('nphp boom');

        $log = file_get_contents(storage_path('logs/laravel.log'));
        $this->assertStringContainsString("nphp boom {$id}", $log);
        $this->assertMatchesRegularExpression('/nphp boom '.$id.'.*\n.*#0 /s', $log);
    }
}
