@extends('layouts.app')

@section('title', 'Log in')

@section('content')
    <form method="POST" action="{{ route('login') }}">
        @csrf
        <label>Email <input type="email" name="email" value="{{ old('email') }}"></label>
        @error('email')
            <x-alert type="error">{{ $message }}</x-alert>
        @enderror
        <label>Password <input type="password" name="password"></label>
        <label><input type="checkbox" name="remember"> Remember me</label>
        <button type="submit">Log in</button>
    </form>
    <a href="{{ route('password.request') }}">Forgot your password?</a>
@endsection
