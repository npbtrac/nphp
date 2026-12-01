<?php

use App\Http\Controllers\PostController;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\Storage;

// Each group of routes exercises items of dev-docs/02-laravel-acceptance.md.
// The pages under /session, /cookie, /csrf and /upload are also driven over
// real HTTP by reference/ref.sh check.

// L01
Route::get('/', function () {
    return view('welcome');
});

// L02: parameters, constraints, optional parameters, named routes, groups.
Route::get('/hello/{name}', fn (string $name) => "Hello, {$name}")
    ->where('name', '[A-Za-z]+')
    ->name('hello');
Route::get('/greet/{name?}', fn (string $name = 'guest') => "Hi, {$name}")->name('greet');
Route::prefix('admin')->name('admin.')->middleware('auth')->group(function () {
    Route::get('/', fn () => 'Admin area')->name('home');
    Route::get('/users/{user}', fn (App\Models\User $user) => "Admin: {$user->email}")->name('user');
});

// L02 and L10: a resource controller with route model binding.
// The auth routes come first so that /posts/create is not read as a post ID.
Route::resource('posts', PostController::class)->except(['index', 'show'])->middleware('auth');
Route::resource('posts', PostController::class)->only(['index', 'show']);

// L11: the page Fortify sends users to after logging in.
Route::get('/dashboard', fn () => view('dashboard'))->middleware('auth')->name('dashboard');

// L03
Route::get('/blade', fn () => view('demo.blade', [
    'text' => '<script>alert(1)</script>',
    'html' => '<strong>bold</strong>',
    'flag' => true,
    'items' => ['one', 'two', 'three'],
]));

// L07: sessions and flash data.
Route::prefix('session')->group(function () {
    Route::get('/put/{value}', function (Request $request, string $value) {
        $request->session()->put('demo', $value);

        return 'stored';
    });
    Route::get('/get', fn (Request $request) => $request->session()->get('demo', 'none'));
    Route::get('/flash/{value}', function (Request $request, string $value) {
        $request->session()->flash('notice', $value);

        return 'flashed';
    });
    Route::get('/flash-read', fn (Request $request) => $request->session()->get('notice', 'none'));
});

// L08: encrypted cookies.
Route::get('/cookie/set', fn () => response('cookie set')->cookie('nphp_demo', 'secret-value', 10));
Route::get('/cookie/get', fn (Request $request) => $request->cookie('nphp_demo') ?? 'none');

// L09: CSRF protection.
Route::get('/csrf', fn () => view('demo.csrf'));
Route::post('/csrf', fn () => 'csrf ok');

// L12: uploads stored on the local disk, and downloads.
Route::post('/upload', function (Request $request) {
    $request->validate(['file' => ['required', 'file', 'max:10240']]);
    $path = Storage::disk('local')->putFile('uploads', $request->file('file'));

    return [
        'name' => basename($path),
        'size' => Storage::disk('local')->size($path),
        'sha1' => sha1(Storage::disk('local')->get($path)),
    ];
});
Route::post('/avatar', function (Request $request) {
    $request->validate(['avatar' => ['required', 'image', 'max:2048']]);

    return ['stored' => basename($request->file('avatar')->store('avatars', 'local'))];
});
Route::get('/uploads/{name}', fn (string $name) => Storage::disk('local')->download("uploads/{$name}"))
    ->where('name', '[A-Za-z0-9]+\.[A-Za-z0-9]+');

// L17: an unhandled exception.
Route::get('/boom', function (Request $request) {
    throw new RuntimeException('nphp boom '.$request->query('id', ''));
});
