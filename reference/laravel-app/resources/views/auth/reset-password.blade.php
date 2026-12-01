@extends('layouts.app')

@section('title', 'Reset password')

@section('content')
    <form method="POST" action="{{ route('password.update') }}">
        @csrf
        <input type="hidden" name="token" value="{{ $request->route('token') }}">
        <label>Email <input type="email" name="email" value="{{ old('email', $request->email) }}"></label>
        <label>Password <input type="password" name="password"></label>
        <label>Confirm password <input type="password" name="password_confirmation"></label>
        <button type="submit">Reset password</button>
    </form>
@endsection
