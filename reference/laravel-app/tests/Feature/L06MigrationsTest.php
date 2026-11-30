<?php

namespace Tests\Feature;

use App\Models\Post;
use App\Models\User;
use Illuminate\Support\Facades\Schema;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

#[Group('L06')]
class L06MigrationsTest extends TestCase
{
    public function test_migrate_fresh_seed_rollback_and_migrate(): void
    {
        $this->artisan('migrate:fresh', ['--seed' => true])->assertSuccessful();
        $this->assertSame(1, User::count());
        $this->assertSame(5, Post::count());
        $this->assertSame(4, Post::published()->count());
        $this->assertSame(12, Post::query()->join('post_tag', 'posts.id', '=', 'post_tag.post_id')->count());

        $this->artisan('migrate:rollback')->assertSuccessful();
        $this->assertFalse(Schema::hasTable('posts'));
        $this->assertFalse(Schema::hasTable('users'));

        $this->artisan('migrate')->assertSuccessful();
        $this->assertTrue(Schema::hasTable('posts'));
        $this->assertSame(0, Post::count());

        // Leave a clean, migrated database for the tests that follow.
        $this->artisan('migrate:fresh')->assertSuccessful();
    }
}
