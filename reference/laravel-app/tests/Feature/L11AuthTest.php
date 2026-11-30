<?php

namespace Tests\Feature;

use App\Models\User;
use Illuminate\Auth\Notifications\ResetPassword;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\Notification;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

/** Login with Laravel Fortify, the backend of the official starter kits. */
#[Group('L11')]
class L11AuthTest extends TestCase
{
    use RefreshDatabase;

    public function test_pages_render(): void
    {
        $this->get('/login')->assertOk()->assertSee('name="password"', false);
        $this->get('/register')->assertOk()->assertSee('name="password_confirmation"', false);
        $this->get('/forgot-password')->assertOk();
    }

    public function test_guests_are_redirected_to_login(): void
    {
        $this->get('/dashboard')->assertRedirect('/login');
    }

    public function test_register(): void
    {
        $this->post('/register', [
            'name' => 'Ann',
            'email' => 'ann@example.com',
            'password' => 'correct-horse-1',
            'password_confirmation' => 'correct-horse-1',
        ])->assertRedirect('/dashboard');

        $this->assertAuthenticated();
        $this->get('/dashboard')->assertSeeText('Logged in as Ann');
    }

    public function test_login_and_logout(): void
    {
        $user = User::factory()->create(['password' => 'correct-horse-1']);

        $this->post('/login', ['email' => $user->email, 'password' => 'wrong'])
            ->assertSessionHasErrors('email');
        $this->assertGuest();

        $this->post('/login', ['email' => $user->email, 'password' => 'correct-horse-1'])
            ->assertRedirect('/dashboard');
        $this->assertAuthenticatedAs($user);

        $this->post('/logout')->assertRedirect('/');
        $this->assertGuest();
    }

    public function test_remember_me(): void
    {
        $user = User::factory()->create(['password' => 'correct-horse-1']);
        $response = $this->post('/login', ['email' => $user->email, 'password' => 'correct-horse-1', 'remember' => 'on']);

        $response->assertCookie(Auth::guard()->getRecallerName());
        $this->assertNotNull($user->fresh()->remember_token);
    }

    public function test_password_reset(): void
    {
        Notification::fake();
        $user = User::factory()->create(['password' => 'old-password-1']);

        $this->post('/forgot-password', ['email' => $user->email])->assertSessionHas('status');

        $token = null;
        Notification::assertSentTo($user, ResetPassword::class, function (ResetPassword $n) use (&$token) {
            $token = $n->token;

            return true;
        });

        $this->get("/reset-password/{$token}?email={$user->email}")->assertOk();
        $this->post('/reset-password', [
            'token' => $token,
            'email' => $user->email,
            'password' => 'new-password-1',
            'password_confirmation' => 'new-password-1',
        ])->assertRedirect('/login');

        $this->post('/login', ['email' => $user->email, 'password' => 'new-password-1'])
            ->assertRedirect('/dashboard');
    }
}
