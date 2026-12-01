<?php

namespace Tests\Feature;

use Illuminate\Http\UploadedFile;
use Illuminate\Support\Facades\Storage;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

/** Through nginx and php-fpm this is also checked by `ref.sh check`. */
#[Group('L12')]
class L12UploadTest extends TestCase
{
    public function test_upload_store_and_download_byte_for_byte(): void
    {
        Storage::fake('local');
        $content = random_bytes(3 * 1024 * 1024);
        $file = UploadedFile::fake()->createWithContent('big.bin', $content);

        $json = $this->post('/upload', ['file' => $file])->assertOk()->json();
        $this->assertSame(strlen($content), $json['size']);
        $this->assertSame(sha1($content), $json['sha1']);
        Storage::disk('local')->assertExists("uploads/{$json['name']}");

        $download = $this->get("/uploads/{$json['name']}")->assertOk()->assertDownload($json['name']);
        $this->assertSame(sha1($content), sha1($download->streamedContent()));
    }

    public function test_too_large_files_are_rejected(): void
    {
        $this->postJson('/upload', ['file' => UploadedFile::fake()->create('huge.bin', 11 * 1024)])
            ->assertJsonValidationErrors('file');
    }
}
