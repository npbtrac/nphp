@extends('layouts.app')

@section('title', 'Register')

@section('content')
    <form method="POST" action="{{ route('register') }}">
        @csrf
        <label>Name <input name="name" value="{{ old('name') }}"></label>
        @error('name')
            <x-alert type="error">{{ $message }}</x-alert>
        @enderror
        <label>Email <input type="email" name="email" value="{{ old('email') }}"></label>
        @error('email')
            <x-alert type="error">{{ $message }}</x-alert>
        @enderror
        <label>Password <input type="password" name="password"></label>
        @error('password')
            <x-alert type="error">{{ $message }}</x-alert>
        @enderror
        <label>Confirm password <input type="password" name="password_confirmation"></label>
        <button type="submit">Register</button>
    </form>
@endsection
