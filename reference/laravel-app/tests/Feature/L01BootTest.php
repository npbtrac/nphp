<?php

namespace Tests\Feature;

use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

#[Group('L01')]
class L01BootTest extends TestCase
{
    public function test_the_welcome_page_renders(): void
    {
        $this->get('/')->assertOk()->assertSee('Laravel');
    }

    public function test_artisan_about_runs(): void
    {
        $this->artisan('about')->assertSuccessful();
    }
}
