<?php

namespace Tests\Feature;

use App\Models\Post;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

#[Group('L02')]
class L02RoutingTest extends TestCase
{
    use RefreshDatabase;

    public function test_parameters_and_constraints(): void
    {
        $this->get('/hello/Ann')->assertOk()->assertSeeText('Hello, Ann');
        $this->get('/hello/123')->assertNotFound();
    }

    public function test_optional_parameters(): void
    {
        $this->get('/greet')->assertSeeText('Hi, guest');
        $this->get('/greet/Bo')->assertSeeText('Hi, Bo');
    }

    public function test_named_routes(): void
    {
        $this->assertSame(url('/hello/World'), route('hello', ['name' => 'World']));
        $this->assertSame('/greet?x=1', route('greet', ['x' => 1], false));
        $this->assertSame(url('/admin'), route('admin.home'));
    }

    public function test_groups_with_prefix_and_middleware(): void
    {
        $this->get('/admin')->assertRedirect('/login');

        $user = User::factory()->create();
        $this->actingAs($user)->get('/admin')->assertOk()->assertSeeText('Admin area');
        $this->actingAs($user)->get("/admin/users/{$user->id}")->assertSeeText("Admin: {$user->email}");
    }

    public function test_resource_controller_and_model_binding(): void
    {
        $post = Post::factory()->published()->create(['title' => 'Bound post']);

        $this->get('/posts')->assertOk()->assertSeeText('Bound post');
        $this->get("/posts/{$post->id}")->assertOk()->assertSeeText('Bound post');
        $this->get('/posts/999999')->assertNotFound();
        $this->get('/posts/create')->assertRedirect('/login');
    }

    public function test_unknown_routes_and_wrong_methods(): void
    {
        $this->get('/no/such/page')->assertNotFound();
        $this->delete('/hello/Ann')->assertStatus(405);
    }
}
