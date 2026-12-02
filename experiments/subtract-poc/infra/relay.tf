data "aws_ssm_parameter" "relay_ami" {
  name = "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64"
}

locals {
  relay_database_parameter = "arn:${data.aws_partition.current.partition}:ssm:${local.region}:${var.expected_account_id}:parameter/subtract-poc/runtime/relay-database-url"
}

resource "aws_iam_role" "relay" {
  name = "${local.project}-relay"
  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect    = "Allow"
      Principal = { Service = "ec2.amazonaws.com" }
      Action    = "sts:AssumeRole"
    }]
  })
}

resource "aws_iam_role_policy_attachment" "relay_ssm" {
  role       = aws_iam_role.relay.name
  policy_arn = "${local.managed_policy}/AmazonSSMManagedInstanceCore"
}

resource "aws_iam_role_policy" "relay_pull" {
  name = "pull-poc-relay-image"
  role = aws_iam_role.relay.name
  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [
      {
        Effect   = "Allow"
        Action   = "ecr:GetAuthorizationToken"
        Resource = "*"
      },
      {
        Effect   = "Allow"
        Action   = ["ecr:GetDownloadUrlForLayer", "ecr:BatchCheckLayerAvailability", "ecr:BatchGetImage"]
        Resource = aws_ecr_repository.images["derper"].arn
      }
    ]
  })
}

resource "aws_iam_role_policy" "relay_database_url" {
  name = "read-poc-relay-database-url"
  role = aws_iam_role.relay.name
  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [
      {
        Effect   = "Allow"
        Action   = "ssm:GetParameter"
        Resource = local.relay_database_parameter
      },
      {
        Effect      = "Deny"
        Action      = "ssm:GetParameter*"
        NotResource = local.relay_database_parameter
      }
    ]
  })
}

resource "aws_iam_instance_profile" "relay" {
  name = aws_iam_role.relay.name
  role = aws_iam_role.relay.name
}

resource "aws_instance" "relay" {
  ami                         = data.aws_ssm_parameter.relay_ami.value
  instance_type               = "t4g.small"
  subnet_id                   = values(aws_subnet.public)[0].id
  associate_public_ip_address = false
  vpc_security_group_ids      = [aws_security_group.relay.id]
  iam_instance_profile        = aws_iam_instance_profile.relay.name
  disable_api_stop            = false
  tags                        = { Name = "${local.project}-relay" }

  metadata_options {
    http_endpoint               = "enabled"
    http_tokens                 = "required"
    http_put_response_hop_limit = 1
  }

  root_block_device {
    volume_type           = "gp3"
    volume_size           = 16
    encrypted             = true
    delete_on_termination = true
    tags                  = local.tags
  }

  credit_specification { cpu_credits = "standard" }

  lifecycle {
    # EC2 reports a public address after the separately managed EIP is attached.
    ignore_changes = [ami, associate_public_ip_address]
  }

  depends_on = [aws_iam_role_policy_attachment.relay_ssm, aws_route_table_association.public]
}

resource "aws_eip" "relay" {
  domain   = "vpc"
  instance = aws_instance.relay.id
}
