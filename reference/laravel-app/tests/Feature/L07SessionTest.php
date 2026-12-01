<?php

namespace Tests\Feature;

use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Session\SessionManager;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

/** Across real HTTP requests this is also checked by `ref.sh check`. */
#[Group('L07')]
class L07SessionTest extends TestCase
{
    use RefreshDatabase;

    public function test_values_survive_between_requests(): void
    {
        $this->get('/session/put/apple')->assertSeeText('stored');
        $this->get('/session/get')->assertSeeText('apple');
    }

    public function test_flash_data_lives_for_one_request(): void
    {
        $this->get('/session/flash/hi')->assertSeeText('flashed');
        $this->get('/session/flash-read')->assertSeeText('hi');
        $this->get('/session/flash-read')->assertSeeText('none');
    }

    #[DataProvider('drivers')]
    public function test_drivers_store_and_load(string $driver): void
    {
        config(['session.driver' => $driver]);
        $store = (new SessionManager($this->app))->driver($driver);
        $store->start();
        $store->put('fruit', 'pear');
        $store->save();

        $loaded = (new SessionManager($this->app))->driver($driver);
        $loaded->setId($store->getId());
        $loaded->start();
        $this->assertSame('pear', $loaded->get('fruit'));
        $loaded->invalidate();
    }

    public static function drivers(): array
    {
        return ['file' => ['file'], 'database' => ['database']];
    }
}
