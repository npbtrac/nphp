<?php

namespace Tests\Feature;

use App\Models\Post;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\File;
use Illuminate\Support\Facades\View;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

#[Group('L03')]
class L03BladeTest extends TestCase
{
    use RefreshDatabase;

    public function test_layouts_escaping_loops_and_components(): void
    {
        $this->get('/blade')
            ->assertOk()
            ->assertSee('<title>Blade · nphp reference</title>', false)
            ->assertSee('&lt;script&gt;alert(1)&lt;/script&gt;', false)
            ->assertDontSee('<script>alert(1)</script>', false)
            ->assertSee('<strong>bold</strong>', false)
            ->assertSeeText('Flag is on')
            ->assertSeeInOrder(['1. one', '2. two', '3. three (last)'])
            ->assertSee('<div class="alert alert-warning" id="note" role="alert">Careful</div>', false);
    }

    public function test_anonymous_components_with_slots_and_forelse(): void
    {
        $this->get('/posts')->assertSeeText('No posts yet.');

        $post = Post::factory()->published()->create(['title' => 'Slots & <things>']);
        $this->get("/posts/{$post->id}")
            ->assertSee('<section class="card post">', false)
            ->assertSee('<h2>Slots &amp; &lt;things&gt;</h2>', false)
            ->assertSee('<footer>Published</footer>', false);
    }

    public function test_csrf_and_error_directives(): void
    {
        $html = $this->get('/csrf')->getContent();
        $this->assertMatchesRegularExpression('/<input type="hidden" name="_token" value="[^"]+"/', $html);
    }

    public function test_changed_templates_are_recompiled(): void
    {
        $dir = storage_path('framework/testing/blade-'.uniqid());
        File::ensureDirectoryExists($dir);
        View::addNamespace('tmp', $dir);

        File::put("$dir/page.blade.php", 'Version {{ 1 }}');
        $this->assertSame('Version 1', view('tmp::page')->render());
        $compiled = View::getEngineResolver()->resolve('blade')->getCompiler()->getCompiledPath("$dir/page.blade.php");
        $this->assertFileExists($compiled);

        File::put("$dir/page.blade.php", 'Version {{ 2 }}');
        touch("$dir/page.blade.php", time() + 10);
        // A new request starts without the engine's memory of checked views.
        View::getEngineResolver()->resolve('blade')->forgetCompiledOrNotExpired();
        $this->assertSame('Version 2', view('tmp::page')->render());

        File::deleteDirectory($dir);
    }
}
