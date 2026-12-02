mock_provider "aws" {
  mock_data "aws_caller_identity" {
    defaults = {
      account_id = "123456789012"
    }
  }

  mock_data "aws_availability_zones" {
    defaults = {
      names = ["us-west-1b", "us-west-1c"]
    }
  }

  mock_data "aws_partition" {
    defaults = {
      partition = "aws"
    }
  }

  mock_resource "aws_iam_role" {
    defaults = {
      arn = "arn:aws:iam::123456789012:role/mock-role"
    }
  }

  mock_resource "aws_eks_cluster" {
    defaults = {
      certificate_authority = [{ data = "Y2E=" }]
    }
  }

  mock_resource "aws_rds_cluster" {
    defaults = {
      master_user_secret = [{
        secret_arn    = "arn:aws:secretsmanager:us-west-1:123456789012:secret:mock-secret"
        secret_status = "active"
        kms_key_id    = ""
      }]
    }
  }
}

variables {
  expected_account_id = "123456789012"
}

run "bootstrap_is_private" {
  command = plan

  assert {
    condition     = local.region == "us-west-1" && aws_eks_cluster.poc.version == "1.36"
    error_message = "The POC must run in Northern California with EKS 1.36."
  }

  assert {
    condition     = aws_eks_cluster.poc.vpc_config[0].endpoint_private_access && !aws_eks_cluster.poc.vpc_config[0].endpoint_public_access
    error_message = "EKS API access must stay private."
  }

  assert {
    condition = (
      length(aws_ecs_service.dashboard) == 0 &&
      length(aws_vpc_security_group_ingress_rule.relay) == 0 &&
      length(aws_vpc_security_group_ingress_rule.https_edge) == 0
    )
    error_message = "Base infrastructure must leave the dashboard and relay closed."
  }

  assert {
    condition = (
      aws_rds_cluster.database.storage_encrypted &&
      aws_rds_cluster.database.manage_master_user_password &&
      !aws_rds_cluster_instance.writer.publicly_accessible
    )
    error_message = "Aurora must be private and encrypted with AWS-managed credential storage."
  }

  assert {
    condition = anytrue([
      for statement in jsondecode(aws_iam_role_policy.relay_database_url.policy).Statement :
      try(
        statement.Effect == "Deny" && statement.Action == "ssm:GetParameter*" &&
        statement.NotResource == "arn:aws:ssm:us-west-1:123456789012:parameter/subtract-poc/runtime/relay-database-url",
        false,
      )
    ])
    error_message = "The relay role must override managed SSM access to unrelated parameters."
  }

  assert {
    condition = (
      one([for doc in local.bootstrap_documents : doc.spec.networkPolicy
      if doc.kind == "NodeClass" && doc.metadata.name == "subtract-poc-sandbox"]) == "DefaultDeny" &&
      one([for doc in local.bootstrap_documents : doc.spec.limits
      if doc.kind == "NodePool" && doc.metadata.name == "subtract-poc-sandbox"]) == { cpu = "8", memory = "32Gi" }
    )
    error_message = "Sandbox workers must start network-denied and default to one m8g.2xlarge."
  }

  assert {
    condition = one([
      for doc in local.bootstrap_documents : doc.spec.egress[0].to[0].networks[0]
      if doc.kind == "ClusterNetworkPolicy" && doc.metadata.name == "subtract-coredns"
    ]) == "172.20.0.10/32"
    error_message = "The DNS exception must target the EKS Auto Mode resolver."
  }
}

run "wrong_account" {
  command = plan

  variables {
    expected_account_id = "321098765432"
  }

  expect_failures = [aws_vpc.poc]
}

run "retired_pilot_account" {
  command = plan

  variables {
    expected_account_id = "299248408064"
  }

  expect_failures = [var.expected_account_id]
}
