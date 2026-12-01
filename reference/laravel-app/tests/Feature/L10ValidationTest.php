<?php

namespace Tests\Feature;

use App\Models\Post;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Http\UploadedFile;
use Illuminate\Support\Facades\Storage;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

#[Group('L10')]
class L10ValidationTest extends TestCase
{
    use RefreshDatabase;

    public function test_errors_are_flashed_and_old_input_kept(): void
    {
        $user = User::factory()->create();
        $this->actingAs($user)->from('/posts/create')
            ->post('/posts', ['title' => 'Kept title', 'body' => 'short', 'status' => 'nope'])
            ->assertRedirect('/posts/create')
            ->assertSessionHasErrors(['body', 'status'])
            ->assertSessionHasInput('title', 'Kept title');

        // Checked in a second submission: with JSON sessions (Laravel 13's
        // default), assertSessionHasErrors() above stops the error bag from
        // reaching the next request in tests.
        $this->actingAs($user)->from('/posts/create')->followingRedirects()
            ->post('/posts', ['title' => 'Kept title', 'body' => 'short', 'status' => 'draft'])
            ->assertSee('value="Kept title"', false)
            ->assertSee('<textarea name="body">short</textarea>', false)
            ->assertSeeText('The body field must be at least 10 characters.');
    }

    public function test_valid_input_is_saved(): void
    {
        $user = User::factory()->create();
        $this->actingAs($user)
            ->post('/posts', ['title' => 'Valid', 'body' => 'Long enough body', 'status' => 'published', 'published_at' => '2026-05-01'])
            ->assertRedirect()
            ->assertSessionHasNoErrors();
        $this->assertDatabaseHas('posts', ['title' => 'Valid', 'status' => 'published']);
    }

    public function test_unique_rule(): void
    {
        $user = User::factory()->create();
        Post::factory()->create(['title' => 'Taken']);
        $this->actingAs($user)
            ->post('/posts', ['title' => 'Taken', 'body' => 'Long enough body', 'status' => 'draft'])
            ->assertSessionHasErrors(['title' => 'The title has already been taken.']);
    }

    public function test_json_requests_get_422(): void
    {
        $user = User::factory()->create();
        $this->actingAs($user)
            ->postJson('/posts', ['title' => str_repeat('x', 101), 'published_at' => 'not a date'])
            ->assertStatus(422)
            ->assertJsonValidationErrors(['title', 'body', 'status', 'published_at'])
            ->assertJsonPath('errors.title.0', 'The title field must not be greater than 100 characters.');
    }

    public function test_email_and_confirmed_rules(): void
    {
        $this->post('/register', ['name' => 'A', 'email' => 'not-an-email', 'password' => 'secret-pass-1', 'password_confirmation' => 'other'])
            ->assertSessionHasErrors(['email', 'password']);
    }

    public function test_file_and_image_rules(): void
    {
        Storage::fake('local');
        $this->postJson('/avatar', ['avatar' => UploadedFile::fake()->create('doc.pdf', 10, 'application/pdf')])
            ->assertJsonValidationErrors(['avatar' => 'The avatar field must be an image.']);
        $this->postJson('/avatar', ['avatar' => UploadedFile::fake()->image('me.png', 20, 20)])
            ->assertOk();
        $this->postJson('/upload', ['file' => 'not a file'])
            ->assertJsonValidationErrors(['file' => 'The file field must be a file.']);
    }
}
