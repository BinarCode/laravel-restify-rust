<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Policies;

use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;

/**
 * Users sign up through the register endpoint, so nobody stores them through the repository.
 */
class UserPolicy
{
    public function allowRestify(User $user): bool
    {
        return true;
    }

    public function show(User $user, User $model): bool
    {
        return true;
    }

    public function store(User $user): bool
    {
        return false;
    }

    public function update(User $user, User $model): bool
    {
        return $user->isAdmin() || $user->is($model);
    }

    public function delete(User $user, User $model): bool
    {
        return $user->isAdmin() && ! $user->is($model);
    }
}
