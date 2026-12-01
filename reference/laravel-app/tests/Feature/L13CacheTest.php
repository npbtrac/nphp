<?php

namespace Tests\Feature;

use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Cache;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

#[Group('L13')]
class L13CacheTest extends TestCase
{
    use RefreshDatabase;

    public static function stores(): array
    {
        return ['file' => ['file'], 'database' => ['database']];
    }

    #[DataProvider('stores')]
    public function test_put_get_remember_forget(string $name): void
    {
        $cache = Cache::store($name);
        $cache->flush();

        $cache->put('color', 'blue', 60);
        $this->assertSame('blue', $cache->get('color'));
        $this->assertSame(['a' => [1, 2]], $cache->remember('arr', 60, fn () => ['a' => [1, 2]]));
        $this->assertSame(['a' => [1, 2]], $cache->remember('arr', 60, fn () => 'not called'));

        $cache->forget('color');
        $this->assertNull($cache->get('color'));
        $this->assertSame('default', $cache->get('color', 'default'));
    }

    #[DataProvider('stores')]
    public function test_expiry(string $name): void
    {
        $cache = Cache::store($name);
        $cache->put('short', 'lived', 10);
        $this->travel(11)->seconds();
        $this->assertNull($cache->get('short'));
    }

    #[DataProvider('stores')]
    public function test_increment(string $name): void
    {
        $cache = Cache::store($name);
        $cache->put('counter', 0, 60);
        $this->assertSame(1, $cache->increment('counter'));
        $this->assertSame(6, $cache->increment('counter', 5));
        $this->assertSame(4, $cache->decrement('counter', 2));
    }
}
