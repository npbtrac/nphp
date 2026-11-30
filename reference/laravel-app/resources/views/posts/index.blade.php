@extends('layouts.app')

@section('title', 'Posts')

@section('content')
    <h1>Posts</h1>
    @forelse ($posts as $post)
        @include('posts._summary', ['post' => $post])
    @empty
        <p>No posts yet.</p>
    @endforelse
    {{ $posts->links() }}
@endsection
