<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Policies;

use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Label;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;

/**
 * Anyone, guests included, reads labels. Only admins change them.
 */
class LabelPolicy
{
    public function allowRestify(?User $user): bool
    {
        return true;
    }

    public function show(?User $user, Label $label): bool
    {
        return true;
    }

    public function store(User $user): bool
    {
        return $user->isAdmin();
    }

    public function update(User $user, Label $label): bool
    {
        return $user->isAdmin();
    }

    public function delete(User $user, Label $label): bool
    {
        return $user->isAdmin();
    }
}
