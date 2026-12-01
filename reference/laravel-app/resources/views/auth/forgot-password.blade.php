@extends('layouts.app')

@section('title', 'Forgot password')

@section('content')
    <form method="POST" action="{{ route('password.email') }}">
        @csrf
        <label>Email <input type="email" name="email" value="{{ old('email') }}"></label>
        @error('email')
            <x-alert type="error">{{ $message }}</x-alert>
        @enderror
        <button type="submit">Email a reset link</button>
    </form>
@endsection
