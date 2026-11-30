@extends('layouts.app')

@section('title', $post->exists ? 'Edit post' : 'New post')

@section('content')
    <form method="POST" action="{{ $post->exists ? route('posts.update', $post) : route('posts.store') }}">
        @csrf
        @if ($post->exists)
            @method('PUT')
        @endif
        <label>Title <input name="title" value="{{ old('title', $post->title) }}"></label>
        @error('title')
            <x-alert type="error" class="field-error">{{ $message }}</x-alert>
        @enderror
        <label>Body <textarea name="body">{{ old('body', $post->body) }}</textarea></label>
        @error('body')
            <x-alert type="error" class="field-error">{{ $message }}</x-alert>
        @enderror
        <select name="status">
            @foreach (\App\Enums\PostStatus::cases() as $status)
                <option value="{{ $status->value }}" @selected(old('status', $post->status?->value) === $status->value)>{{ $status->label() }}</option>
            @endforeach
        </select>
        <button type="submit">Save</button>
    </form>
@endsection
